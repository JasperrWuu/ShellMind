use super::{
    Action, Arc, AtomicBool, Config, Duration, Event, Instant, Ordering, PtySize, Result, Store,
    mpsc,
};
use russh::{ChannelMsg, client, keys::*};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::oneshot,
    time::{sleep, timeout},
};
use tokio_serial::SerialStream;
mod telnet;
use telnet::Telnet;
type Sink = Arc<dyn Fn(Event) -> bool + Send + Sync>;
const LIMIT: Duration = Duration::from_secs(15);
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
}
enum Transport {
    Ssh(Box<Ssh>),
    Tcp(TcpStream, Telnet),
    Serial(SerialStream),
}
async fn confirmed(ch: &mut Channel) -> Result<()> {
    loop {
        match ch.wait().await {
            Some(ChannelMsg::Success) => return Ok(()),
            Some(ChannelMsg::Failure | ChannelMsg::Close | ChannelMsg::Eof) | None => {
                return Err("SSH 服务端拒绝伪终端或交互 shell".into());
            }
            _ => {}
        }
    }
}
struct Connection {
    size: PtySize,
    store: Store,
    rx: mpsc::Receiver<Action>,
    emit: Sink,
}
impl Connection {
    async fn ssh(
        &self,
        host: String,
        port: u16,
        user: String,
        key: Option<String>,
        secret: String,
    ) -> Result<Transport> {
        let mut options = client::Config::default();
        options.keepalive_interval = Some(Duration::from_secs(30));
        options.keepalive_max = 3;
        let (tx, request) = oneshot::channel();
        let connect = client::connect(Arc::new(options), (host.as_str(), port), Verify(Some(tx)));
        tokio::pin!(connect);
        // The host-key callback cannot complete until this specific handshake is approved.
        let (blob, algorithm, fp, reply) = tokio::select! {
        _=sleep(LIMIT)=>return Err("SSH 连接超时".into()),
        _=&mut connect=>return Err("SSH 连接失败，请核对主机、端口和服务".into()),
        r=request=>r.map_err(|_|"SSH 握手失败")?
        };
        if !self.store.trusted(&host, port, &blob, false)? {
            if !(self.emit)(Event::Trust(algorithm, fp)) {
                return Err("窗口已关闭".into());
            }
            let wait = async {
                loop {
                    if let Ok(Action::Answer(ok)) = self.rx.try_recv() {
                        break ok;
                    }
                    sleep(Duration::from_millis(20)).await;
                }
            };
            if !timeout(Duration::from_secs(180), wait)
                .await
                .map_err(|_| "主机确认已超时")?
            {
                return Err("已取消信任".into());
            }
            self.store.trusted(&host, port, &blob, true)?;
        }
        reply.send(true).map_err(|_| "SSH 握手中断")?;
        timeout(LIMIT, async {
            let mut session = connect.await.map_err(|_| "SSH 握手失败")?;
            let auth = if let Some(path) = key {
                let k = load_secret_key(path, (!secret.is_empty()).then_some(secret.as_str()))
                    .map_err(|_| "无法读取私钥，请检查文件和口令")?;
                let alg = session
                    .best_supported_rsa_hash()
                    .await
                    .map_err(|_| "无法协商签名算法")?
                    .flatten();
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
            confirmed(&mut channel).await?;
            channel
                .request_shell(true)
                .await
                .map_err(|_| "无法启动交互 shell")?;
            confirmed(&mut channel).await?;
            Ok(Transport::Ssh(Box::new(Ssh {
                channel,
                _session: session,
            })))
        })
        .await
        .map_err(|_| "SSH 验证或启动超时")?
    }
    async fn start(&self, c: Config, secret: String) -> Result<Transport> {
        match c {
            Config::SSH {
                host,
                port,
                user,
                key,
            } => self.ssh(host, port, user, key, secret).await,
            Config::Telnet { host, port, user } => {
                if secret.chars().any(char::is_control) {
                    return Err("Telnet 密码不能含控制字符".into());
                }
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
    async fn drive(&self, c: Config, secret: String) -> Result<()> {
        let mut io = self.start(c, secret).await?;
        if !(self.emit)(Event::Ready) {
            return Ok(());
        }
        let (mut sent, mut ack) = (0u32, 0u32);
        let mut progress = Instant::now();
        let mut buffer = [0; 16384];
        let mut tick = tokio::time::interval(Duration::from_millis(5));
        let mut ended = false;
        loop {
            if ended && sent == ack {
                return Ok(());
            }
            if sent > ack && progress.elapsed() > Duration::from_secs(10) {
                return Err("终端未响应，输出可能不完整".into());
            }
            tokio::select! {
            _=tick.tick()=>{
            if let Transport::Tcp(_,t)=&mut io{t.expire_login()}
            for _ in 0..32{
            let Ok(a)=self.rx.try_recv() else{break};
            match a{
            Action::Ack(n) if n<=sent&&n>ack=>{ack=n;progress=Instant::now()},
            Action::Input(_) | Action::Size(_) if !ended=>timeout(LIMIT,io.write(a)).await.map_err(|_|"写入超时，执行结果未知")??,
            _=>{}
            }
            }
            },
            chunk=io.read(&mut buffer),if !ended&&sent-ack<16=>{
            let Some(data)=chunk? else{ended=true;continue};
            let data=if let Transport::Tcp(tcp,t)=&mut io{
            let(out,reply)=t.decode(&data);
            if !reply.is_empty(){timeout(LIMIT,tcp.write_all(&reply)).await.map_err(|_|"协商超时")?.map_err(|_|"协商中断")?}
            out
            }else{data};
            if data.is_empty(){continue}
            if ack==sent{progress=Instant::now()}
            sent+=1;
            if !(self.emit)(Event::Bytes(sent,data)){return Err("终端视图不可用".into())}
            }
            }
        }
    }
}
impl Transport {
    async fn read(&mut self, buf: &mut [u8]) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Ssh(ssh) => match ssh.channel.wait().await {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    Ok(Some(data.to_vec()))
                }
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => Ok(None),
                _ => Ok(Some(vec![])),
            },
            Self::Tcp(tcp, _) => {
                let n = tcp.read(buf).await.map_err(|_| "Telnet 连接中断")?;
                if n == 0 {
                    return Ok(None);
                }
                Ok(Some(buf[..n].to_vec()))
            }
            Self::Serial(s) => {
                let n = s.read(buf).await.map_err(|_| "串口连接中断，请刷新设备")?;
                if n == 0 {
                    return Err("串口设备已断开".into());
                }
                Ok(Some(buf[..n].to_vec()))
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
    store: Store,
    rx: mpsc::Receiver<Action>,
    stop: Arc<AtomicBool>,
    emit: Sink,
) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "无法启动连接任务")?;
    let conn = Connection {
        size,
        store,
        rx,
        emit,
    };
    rt.block_on(async {
        tokio::select! {
        result=conn.drive(c,secret)=>result,
        _=async{while !stop.load(Ordering::Acquire){sleep(Duration::from_millis(10)).await}}=>Ok(())
        }
    })
}
