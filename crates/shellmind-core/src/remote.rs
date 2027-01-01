use super::{Action, Arc, Config, Duration, Event, OutputWindow, PtySize, Repository, Result};
use russh::{AlgorithmKind, ChannelMsg, cipher, client, kex, keys::*};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{mpsc, oneshot},
    time::{sleep, sleep_until, timeout},
};
use tokio_serial::SerialStream;
mod telnet;
use telnet::Telnet;
type Sink = Arc<dyn Fn(Event) -> bool + Send + Sync>;
const LIMIT: Duration = Duration::from_secs(15);
fn ssh_options() -> client::Config {
    let mut options = client::Config::default();
    options.keepalive_interval = Some(Duration::from_secs(30));
    options.keepalive_max = 3;
    // Some appliances support only NIST ECDH or AES-128-GCM. russh does
    // not advertise these even when the corresponding features are built.
    let pref = &mut options.preferred;
    pref.kex.to_mut().extend([
        kex::ECDH_SHA2_NISTP256,
        kex::ECDH_SHA2_NISTP384,
        kex::ECDH_SHA2_NISTP521,
        kex::DH_G16_SHA512,
    ]);
    pref.cipher.to_mut().push(cipher::AES_128_GCM);
    // Keep previously trusted RSA-SHA2 hosts on the same host key even
    // when they also offer a newly supported ECDSA key.
    pref.key.to_mut().sort_by_key(|algo| match algo {
        Algorithm::Ed25519 => 0,
        Algorithm::Rsa { hash: Some(_) } => 1,
        Algorithm::Ecdsa { .. } => 2,
        _ => 3,
    });
    options
}

fn ssh_connect_error(err: russh::Error) -> String {
    use russh::Error::*;
    match err {
        NoCommonAlgo { kind, theirs, .. } => {
            let name = match kind {
                AlgorithmKind::Kex => "密钥交换",
                AlgorithmKind::Key => "主机密钥",
                AlgorithmKind::Cipher => "加密",
                AlgorithmKind::Mac => "消息认证",
                AlgorithmKind::Compression => "压缩",
            };
            // The peer's offer is untrusted. Only render short algorithm names.
            let offered = theirs
                .into_iter()
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 64
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"@._+-".contains(&c))
                })
                .take(5)
                .collect::<Vec<_>>();
            let mut msg = format!("SSH 握手失败，双方没有共同的{name}算法");
            if !offered.is_empty() {
                msg.push_str(&format!("（对端提供 {}）", offered.join("、")));
            }
            msg
        }
        Version => "对端未返回有效的 SSH 版本，请检查服务和端口".into(),
        UnknownKey | WrongServerSig | Signature(_) => "SSH 主机密钥或签名验证失败".into(),
        Disconnect | HUP => "SSH 握手期间对端关闭了连接".into(),
        IO(e) => format!("SSH 连接失败，{e}"),
        StrictKeyExchangeViolation { .. } => "SSH 对端未遵循严格密钥交换协议".into(),
        _ => format!("SSH 握手失败，{err}"),
    }
}

#[test]
fn ssh_negotiation_error_shows_only_safe_algorithm_names() {
    let message = ssh_connect_error(russh::Error::NoCommonAlgo {
        kind: AlgorithmKind::Kex,
        ours: vec![],
        theirs: vec!["unknown-alg@example.com".into(), "malformed\r\n".into()],
    });
    assert!(message.contains("密钥交换"));
    assert!(message.contains("unknown-alg@example.com"));
    assert!(!message.contains("malformed"));
}

type Challenge = (Vec<u8>, String, String, oneshot::Sender<bool>);
struct Verify(Option<oneshot::Sender<Challenge>>);
impl client::Handler for Verify {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        k: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = k else {
            return Ok(false);
        };
        let (tx, rx) = oneshot::channel();
        let Some(request) = self.0.take() else {
            return Ok(false);
        };
        let Ok(blob) = key.to_bytes() else {
            return Ok(false);
        };
        if request
            .send((
                blob,
                key.algorithm().to_string(),
                key.fingerprint(HashAlg::Sha256).to_string(),
                tx,
            ))
            .is_err()
        {
            return Ok(false);
        }
        Ok(rx.await.unwrap_or(false))
    }
}
type Channel = russh::Channel<client::Msg>;
struct Ssh {
    channel: Channel,
    _session: client::Handle<Verify>,
    early: Vec<u8>,
}
enum Transport {
    Ssh(Box<Ssh>),
    Tcp(TcpStream, Telnet),
    Serial(SerialStream),
}
async fn confirmed(ch: &mut Channel, early: &mut Vec<u8>) -> Result<()> {
    loop {
        match ch.wait().await {
            Some(ChannelMsg::Success) => return Ok(()),
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                if data.len() > 65536 - early.len() {
                    return Err("SSH 就绪前输出过多，内容可能不完整".into());
                }
                early.extend_from_slice(&data);
            }
            Some(ChannelMsg::Failure | ChannelMsg::Close | ChannelMsg::Eof) | None => {
                return Err("SSH 服务端拒绝伪终端或交互 shell".into());
            }
            _ => {}
        }
    }
}
struct Connection {
    size: PtySize,
    store: Repository,
    rx: mpsc::Receiver<Action>,
    emit: Sink,
    flow: super::Flow,
}
impl Connection {
    async fn ssh(
        &mut self,
        host: String,
        port: u16,
        user: String,
        key: Option<String>,
        secret: String,
    ) -> Result<Transport> {
        let (tx, request) = oneshot::channel();
        let connect = client::connect(
            Arc::new(ssh_options()),
            (host.as_str(), port),
            Verify(Some(tx)),
        );
        tokio::pin!(connect);
        // The host-key callback cannot complete until this specific handshake is approved.
        let (blob, algorithm, fp, reply) = tokio::select! {
            _ = sleep(LIMIT) => return Err("SSH 连接超时".into()),
            result = &mut connect => {
                result.map_err(ssh_connect_error)?;
                return Err("SSH 未收到主机密钥，已停止连接".into());
            }
            // On failure the callback sender may drop before connect finishes.
            // Ignore that cancellation and let connect report the actual cause.
            Ok(challenge) = request => challenge,
        };
        if !self
            .store
            .with_store(|s| s.trusted(&host, port, &blob, false))?
        {
            if !(self.emit)(Event::Trust(algorithm, fp)) {
                return Err("窗口已关闭".into());
            }
            let answer = timeout(Duration::from_secs(180), self.rx.recv())
                .await
                .map_err(|_| "主机确认已超时")?;
            if !matches!(answer, Some(Action::Answer(true))) {
                return Err("已取消信任".into());
            }
            self.store
                .with_store(|s| s.trusted(&host, port, &blob, true))?;
        }
        if *self.flow.stop.borrow() {
            return Err("连接已取消".into());
        }
        reply.send(true).map_err(|_| "SSH 握手中断")?;
        timeout(LIMIT, async {
            let mut session = connect.await.map_err(ssh_connect_error)?;
            let auth = if let Some(path) = key {
                let passphrase = zeroize::Zeroizing::new(secret);
                let k = load_secret_key(
                    path,
                    (!passphrase.is_empty()).then_some(passphrase.as_str()),
                )
                .map_err(|err| match err {
                    Error::IO(_) => "无法读取 SSH 私钥，请检查文件路径和权限",
                    Error::KeyIsEncrypted => "SSH 私钥已加密，请输入私钥口令",
                    _ => "无法载入 SSH 私钥，请检查文件格式和私钥口令",
                })?;
                drop(passphrase);
                if *self.flow.stop.borrow() {
                    return Err("连接已取消".into());
                }
                let alg = if k.algorithm().is_rsa() {
                    session
                        .best_supported_rsa_hash()
                        .await
                        .map_err(|_| "无法协商签名算法")?
                        .flatten()
                } else {
                    None
                };
                session
                    .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(k), alg))
                    .await
            } else {
                session.authenticate_password(user, secret).await
            }
            .map_err(|_| "SSH 认证中断")?;
            if !auth.success() {
                return Err("身份验证失败，请重新核对凭据".into());
            }
            let mut channel = session
                .channel_open_session()
                .await
                .map_err(|_| "SSH 会话打开失败")?;
            let mut early = Vec::new();
            channel
                .request_pty(
                    true,
                    "xterm-256color",
                    self.size.cols.into(),
                    self.size.rows.into(),
                    0,
                    0,
                    &[],
                )
                .await
                .map_err(|_| "无法请求 PTY")?;
            confirmed(&mut channel, &mut early).await?;
            channel
                .request_shell(true)
                .await
                .map_err(|_| "无法启动交互 shell")?;
            confirmed(&mut channel, &mut early).await?;
            Ok(Transport::Ssh(Box::new(Ssh {
                channel,
                _session: session,
                early,
            })))
        })
        .await
        .map_err(|_| "SSH 验证或启动超时")?
    }
    async fn start(&mut self, c: Config, secret: String) -> Result<Transport> {
        c.validate_secret(&secret)?;
        match c {
            Config::SSH {
                host,
                port,
                user,
                key,
            } => self.ssh(host, port, user, key, secret).await,
            Config::Telnet { host, port, user } => {
                let tcp = timeout(LIMIT, TcpStream::connect((host.as_str(), port)))
                    .await
                    .map_err(|_| "Telnet 连接超时")?
                    .map_err(|_| "Telnet 连接失败，请检查地址和端口")?;
                Ok(Transport::Tcp(
                    tcp,
                    Telnet::new(self.size).login(user, secret),
                ))
            }
            Config::Serial {
                device,
                baud,
                bits,
                stops,
                parity,
                flow,
            } => {
                use tokio_serial::*;
                let stream = tokio_serial::new(device, baud)
                    .data_bits(match bits {
                        5 => DataBits::Five,
                        6 => DataBits::Six,
                        7 => DataBits::Seven,
                        _ => DataBits::Eight,
                    })
                    .stop_bits(if stops == 2 {
                        StopBits::Two
                    } else {
                        StopBits::One
                    })
                    .parity(match parity.as_str() {
                        "Odd" => Parity::Odd,
                        "Even" => Parity::Even,
                        _ => Parity::None,
                    })
                    .flow_control(match flow.as_str() {
                        "Hardware" => FlowControl::Hardware,
                        "Software" => FlowControl::Software,
                        _ => FlowControl::None,
                    })
                    .open_native_async()
                    .map_err(|_| "无法打开串口，请检查设备、参数或占用情况")?;
                Ok(Transport::Serial(stream))
            }
            _ => Err("不支持此连接方式".into()),
        }
    }
    async fn drive(&mut self, c: Config, secret: String) -> Result<()> {
        let mut io = self.start(c, secret).await?;
        if !(self.emit)(Event::Ready) {
            return Ok(());
        }
        let mut window = OutputWindow::new();
        if let Transport::Ssh(ssh) = &mut io {
            for chunk in std::mem::take(&mut ssh.early).chunks(16384) {
                window.send(chunk.to_vec(), &*self.emit)?;
            }
        }
        let mut buffer = [0; 16384];
        let mut ended = false;
        let mut login_pending = matches!(io, Transport::Tcp(..));
        let expiry = sleep(Duration::from_secs(30));
        tokio::pin!(expiry);
        while !ended || window.pending() {
            tokio::select! {
                _ = &mut expiry, if login_pending => {
                    login_pending = false;
                    if let Transport::Tcp(_, t) = &mut io {
                        t.expire_login();
                    }
                }
                _ = sleep_until(window.deadline), if window.pending() => self.flow.check_progress(&mut window)?,
                _ = self.flow.ack.changed(), if window.pending() => window.ack(*self.flow.ack.borrow_and_update()),
                action = self.rx.recv() => match action {
                    Some(a @ (Action::Input(_) | Action::Size(_))) if !ended => {
                        timeout(LIMIT, io.write(a)).await.map_err(|_| "写入超时，执行结果未知")??;
                    }
                    None => break,
                    _ => {}
                },
                chunk = io.read(&mut buffer), if !ended && window.can_read() => {
                    let Some(data) = chunk? else { self.flow.drain();ended = true; continue };
                    let data = if let Transport::Tcp(tcp, t) = &mut io {
                        let (out, reply) = t.decode(&data);
                        if !reply.is_empty() {
                            let reply=zeroize::Zeroizing::new(reply);
                            timeout(LIMIT, tcp.write_all(&reply)).await
                                .map_err(|_| "协商超时")?.map_err(|_| "协商中断")?;
                        }
                        out
                    } else { data.into_owned() };
                    if !data.is_empty() {
                        window.send(data, &*self.emit)?;
                    }
                }
            }
        }
        Ok(())
    }
}
impl Transport {
    async fn read<'a>(&mut self, buf: &'a mut [u8]) -> Result<Option<std::borrow::Cow<'a, [u8]>>> {
        match self {
            Self::Ssh(ssh) => match ssh.channel.wait().await {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    Ok(Some(data.to_vec().into()))
                }
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => Ok(None),
                _ => Ok(Some(Vec::new().into())),
            },
            Self::Tcp(tcp, _) => {
                let n = tcp.read(buf).await.map_err(|_| "Telnet 连接中断")?;
                if n == 0 {
                    return Ok(None);
                }
                Ok(Some((&buf[..n]).into()))
            }
            Self::Serial(s) => {
                let n = s
                    .read(buf)
                    .await
                    .map_err(|_| "串口连接中断，请检查设备后重新连接")?;
                if n == 0 {
                    return Err("串口设备已断开".into());
                }
                Ok(Some((&buf[..n]).into()))
            }
        }
    }
    async fn write(&mut self, a: Action) -> Result<()> {
        match (self, a) {
            (Self::Ssh(s), Action::Input(b)) => {
                s.channel.data_bytes(b).await.map_err(|_| "SSH 写入中断")?
            }
            (Self::Ssh(s), Action::Size(z)) => s
                .channel
                .window_change(z.cols.into(), z.rows.into(), 0, 0)
                .await
                .map_err(|_| "SSH 尺寸调整失败")?,
            (Self::Serial(s), Action::Input(b)) => {
                s.write_all(&b).await.map_err(|_| "串口写入失败")?
            }
            (Self::Tcp(s, t), a) => {
                let b = t.encode(a);
                s.write_all(&b).await.map_err(|_| "Telnet 写入中断")?
            }
            _ => {}
        }
        Ok(())
    }
}
pub fn run(
    size: PtySize,
    c: Config,
    secret: String,
    store: Repository,
    rx: mpsc::Receiver<Action>,
    flow: super::Flow,
    emit: Sink,
) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "无法启动连接任务")?;
    let mut stop = flow.stop.clone();
    let mut conn = Connection {
        size,
        store,
        rx,
        flow,
        emit,
    };
    rt.block_on(async {
        tokio::select! {
            biased;
            _ = stop.changed() => Ok(()),
            result = conn.drive(c, secret) => result,
        }
    })
}
