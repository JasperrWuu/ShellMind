use super::*;
use ironrdp::{
    connector::{self, connection_activation::ConnectionActivationState as Activation},
    core::WriteBuf,
    displaycontrol::client::DisplayControlClient,
    dvc::DrdynvcClient,
    graphics::image_processing::PixelFormat,
    pdu::{
        gcc::{ConnectionType, KeyboardType, RdpVersion},
        rdp::{
            capability_sets::{MajorPlatformType, RailSupportLevel},
            client_info::{PerformanceFlags, TimezoneInfo},
        },
    },
    session::{
        ActiveStageBuilder, ActiveStageOutput as Output, DrawingOrdersConfig, image::DecodedImage,
    },
};
use ironrdp_tokio::{FramedWrite, TokioFramed, reqwest::ReqwestNetworkClient};
use sha2::{Digest, Sha256};
use tokio::{
    net::TcpStream,
    time::{Duration, Instant, sleep, timeout},
};

type Wire = TokioFramed<ironrdp_tls::TlsStream<TcpStream>>;
type Outcome<T> = std::result::Result<T, Failure>;
#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    Network,
    Refused,
    Certificate,
    Auth,
    Protocol,
    Render,
    NoFrame,
    Untrusted(String, String),
}
impl Failure {
    fn category(&self) -> &'static str {
        match self {
            Self::Network | Self::Refused => "network",
            Self::Certificate | Self::Untrusted(..) => "certificate",
            Self::Auth => "authentication",
            Self::Protocol => "protocol",
            Self::Render | Self::NoFrame => "render",
        }
    }
    fn message(&self) -> &'static str {
        match self {
            Self::Network => "网络中断或连接超时，请检查网络和远程桌面服务。",
            Self::Refused => "目标拒绝连接，请检查地址、端口和远程桌面服务。",
            Self::Certificate | Self::Untrusted(..) => "证书验证失败或已取消。",
            Self::Auth => "NLA 身份验证失败，请检查域、用户名、密码和远程登录权限。",
            Self::Protocol => "远程桌面协议协商失败或服务器策略不支持此连接。",
            Self::Render => "无法显示远程桌面，请检查分辨率。",
            Self::NoFrame => "未收到远程画面，连接超时",
        }
    }
    fn retry(&self, n: u32) -> Option<Duration> {
        (matches!(self, Self::Network) && n < 5).then(|| Duration::from_secs(1 << n))
    }
}
fn network(e: std::io::Error) -> Failure {
    use std::io::ErrorKind::*;
    match e.kind() {
        ConnectionRefused => Failure::Refused,
        TimedOut | ConnectionReset | ConnectionAborted | UnexpectedEof | BrokenPipe
        | NetworkUnreachable | HostUnreachable | NotConnected => Failure::Network,
        _ => Failure::Protocol,
    }
}
#[allow(deprecated)]
fn config(login: &Login, (width, height): Size) -> connector::Config {
    let (domain, user) = login
        .user
        .split_once('\\')
        .map_or((None, login.user.as_str()), |(d, u)| {
            (Some(d.to_owned()), u)
        });
    connector::Config {
        credentials: connector::Credentials::UsernamePassword {
            username: user.to_owned(),
            password: login.secret.to_string(),
        },
        domain,
        // Offer only HYBRID/HYBRID_EX (TLS with CredSSP). No TLS-only fallback.
        enable_tls: false,
        enable_credssp: true,
        enable_standard_rdp_security: false,
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_layout: 0,
        keyboard_functional_keys_count: 12,
        connection_type: ConnectionType::Lan,
        ime_file_name: String::new(),
        dig_product_id: String::new(),
        desktop_size: connector::DesktopSize { width, height },
        monitor_layout: None,
        bitmap: None,
        client_build: 0,
        client_name: "ShellMind".into(),
        client_dir: "ShellMind.exe".into(),
        platform: MajorPlatformType::WINDOWS,
        enable_server_pointer: true,
        request_data: None,
        autologon: false,
        enable_audio_playback: false,
        enable_audio_capture: false,
        redirect_multiple_audio_devices: false,
        audio_playback_mode: None,
        compression_type: None,
        pointer_software_rendering: false,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
        rdp_version: RdpVersion::V5_PLUS,
        performance_flags: PerformanceFlags::default(),
        desktop_scale_factor: 0,
        desktop_physical_size: None,
        desktop_orientation: None,
        device_scale_factor: None,
        monitor_extended_layout: None,
        relative_mouse_input: false,
        hardware_id: None,
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        dynamic_time_zone: None,
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: RailSupportLevel::empty(),
    }
}
async fn connect(
    shared: &Arc<Shared>,
    login: &Login,
    size: Size,
    pin: Option<String>,
) -> Outcome<(Wire, connector::ConnectionResult)> {
    shared.event("connecting", "正在连接");
    let tcp = TcpStream::connect((login.host.as_str(), login.port))
        .await
        .map_err(network)?;
    tcp.set_nodelay(true).map_err(network)?;
    let mut client =
        connector::ClientConnector::new(config(login, size), tcp.local_addr().map_err(network)?);
    if login.follow {
        client = client.with_static_channel(
            DrdynvcClient::new()
                .with_dynamic_channel(DisplayControlClient::new(|_| Ok(Vec::new()))),
        );
    }
    if login.clipboard {
        client = client.with_static_channel(clipboard::client(shared));
    }
    let mut plain = TokioFramed::new(tcp);
    let upgrade = ironrdp_tokio::connect_begin(&mut plain, &mut client)
        .await
        .map_err(|_| Failure::Protocol)?;
    let (tcp, left) = plain.into_inner();
    if !left.is_empty() {
        return Err(Failure::Protocol);
    }
    shared.event("tls", "正在验证证书");
    // The verifier checks both the chain and the target first. Reject the
    // initial handshake on any error. An explicit exception is leaf-specific.
    let problem = Arc::new(Mutex::new(None));
    let out = problem.clone();
    let accepted = pin.clone();
    let verify = Arc::new(move |der: &[u8], _: &str, reason: &str| {
        let digest = format!("{:X}", Sha256::digest(der));
        if pin.as_ref() == Some(&digest) {
            return true;
        }
        *out.lock().unwrap() = Some(Failure::Untrusted(
            digest,
            reason.chars().take(240).collect(),
        ));
        false
    });
    let (tls, cert) =
        ironrdp_tls::upgrade_with_certificate_validation_callback(tcp, &login.host, verify)
            .await
            .map_err(|e| {
                problem
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap_or_else(|| match network(e) {
                        Failure::Network => Failure::Network,
                        _ => Failure::Certificate,
                    })
            })?;
    // Valid chains skip the callback. A one-time exception must still
    // match the exact certificate shown to the user before sending NLA.
    if let Some(expected) = accepted {
        let leaf = tls
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|certs| certs.first())
            .ok_or(Failure::Certificate)?;
        if format!("{:X}", Sha256::digest(leaf.as_ref())) != expected {
            return Err(Failure::Certificate);
        }
    }
    let key = ironrdp_tls::extract_tls_server_public_key(&cert)
        .ok_or(Failure::Certificate)?
        .to_vec();
    let mut wire = TokioFramed::new(tls);
    let upgraded = ironrdp_tokio::mark_as_upgraded(upgrade, &mut client);
    if !client.should_perform_credssp() {
        return Err(Failure::Auth);
    }
    shared.event("auth", "正在进行 NLA 身份验证");
    let result = ironrdp_tokio::connect_finalize(
        upgraded,
        client,
        &mut wire,
        &mut ReqwestNetworkClient::new(),
        login.host.as_str().into(),
        key,
        None,
    )
    .await
    .map_err(|e| match e.kind() {
        connector::ConnectorErrorKind::Credssp(_) | connector::ConnectorErrorKind::AccessDenied => {
            Failure::Auth
        }
        _ => Failure::Protocol,
    })?
    .into_connected()
    .map_err(|_| Failure::Protocol)?;
    Ok((wire, result))
}
async fn establish(
    shared: &Arc<Shared>,
    login: &Login,
    size: Size,
    pin: &mut Option<String>,
) -> Outcome<(Wire, connector::ConnectionResult)> {
    let attempt = |pin| timeout(Duration::from_secs(45), connect(shared, login, size, pin));
    match attempt(pin.clone()).await.map_err(|_| Failure::Network)? {
        Err(Failure::Untrusted(fingerprint, reason)) => {
            let (answer, rx) = oneshot::channel();
            *shared.challenge.lock().unwrap() = Some(Challenge {
                fingerprint: fingerprint.clone(),
                answer,
            });
            shared.send(
                "certificate",
                reason,
                Some(fingerprint.clone()),
                Some("certificate"),
            );
            let accept = timeout(Duration::from_secs(120), rx).await;
            shared.challenge.lock().unwrap().take();
            if !matches!(accept, Ok(Ok(true))) {
                return Err(Failure::Certificate);
            }
            *pin = Some(fingerprint);
            attempt(pin.clone()).await.map_err(|_| Failure::Network)?
        }
        other => other,
    }
}
fn image(size: connector::DesktopSize) -> Outcome<DecodedImage> {
    let (w, h) = (size.width, size.height);
    if w == 0 || h == 0 || w > 8192 || h > 8192 || u32::from(w) * u32::from(h) > 16_777_216 {
        return Err(Failure::Render);
    }
    Ok(DecodedImage::new(PixelFormat::BgrA32, w, h))
}
async fn write(wire: &mut Wire, bytes: &[u8]) -> Outcome<()> {
    timeout(Duration::from_secs(8), wire.write_all(bytes))
        .await
        .map_err(|_| Failure::Network)?
        .map_err(network)
}
async fn active(
    shared: &Arc<Shared>,
    login: &Login,
    rx: &mut watch::Receiver<Size>,
    pin: &mut Option<String>,
) -> Outcome<()> {
    let initial = *rx.borrow_and_update();
    let (mut wire, c) = establish(shared, login, initial, pin).await?;
    let mut pixels = image(c.desktop_size)?;
    let mut stage = ActiveStageBuilder {
        static_channels: c.static_channels,
        user_channel_id: c.user_channel_id,
        io_channel_id: c.io_channel_id,
        message_channel_id: c.message_channel_id,
        share_id: c.share_id,
        compression_type: c.compression_type,
        enable_server_pointer: c.enable_server_pointer,
        pointer_software_rendering: c.pointer_software_rendering,
    }
    .build();
    stage.set_drawing_orders(
        c.drawing_orders_color_depth
            .map(|color_depth| DrawingOrdersConfig { color_depth }),
    );
    let queue = Arc::new(input::Queue::default());
    let mut ready = false;
    shared.event("waiting", "等待远程首帧");
    let mut deadline = Some(Instant::now() + Duration::from_secs(30));
    let mut resize: Option<Instant> = None;
    let mut resized = initial;
    let mut recovery = (c.refresh_rect_support, c.suppress_output_support);
    let mut caps = false;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        if shared.closed.load(Ordering::Acquire) {
            // The UI has already stopped capture and appended all releases.
            // Finish this generation only. Never carry packets into a retry.
            use tokio::io::AsyncWriteExt;
            let mut final_frames = stage
                .process_fastpath_input(&mut pixels, &queue.drain())
                .map_err(|_| Failure::Protocol)?;
            final_frames.extend(stage.graceful_shutdown().map_err(|_| Failure::Protocol)?);
            for frame in final_frames {
                if let Output::ResponseFrame(bytes) = frame {
                    write(&mut wire, &bytes).await?;
                }
            }
            let _ = wire.get_inner_mut().0.shutdown().await;
            return Ok(());
        }
        let outputs = tokio::select! {
            result = wire.read_pdu() => {
                let (action, pdu) = result.map_err(network)?;
                stage.process(&mut pixels, action, &pdu, wire.last_read_at()).map_err(|_| Failure::Protocol)?
            }
            packet = queue.next(), if ready => {
                stage.process_fastpath_input(&mut pixels, &packet).map_err(|_| Failure::Protocol)?
            }
            _ = rx.changed(), if login.follow => {
                resize = Some(Instant::now() + Duration::from_millis(200));
                continue
            }
            _ = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                return Err(Failure::NoFrame)
            }
            _ = tokio::time::sleep_until(resize.unwrap_or_else(Instant::now)), if caps && ready && resize.is_some() => {
                resize = None;
                let size = *rx.borrow_and_update();
                if size != resized {
                    resized = size;
                    if let Some(Ok(bytes)) = stage.encode_resize(size.0.into(), size.1.into(), None, None) {
                        write(&mut wire, &bytes).await?;
                    }
                }
                continue
            }
            _ = tick.tick(), if login.clipboard => {
                for frame in clipboard::poll(&mut stage) {
                    write(&mut wire, &frame).await?;
                }
                continue
            }
        };
        if login.follow && !caps && stage.display_control_ready() == Some(true) {
            caps = true;
            shared.event("display", "动态分辨率可用");
        }
        if stage.take_bitmap_recovery_request() {
            for bytes in stage
                .request_full_redraw(pixels.width(), pixels.height(), recovery.0, recovery.1)
                .map_err(|_| Failure::Protocol)?
            {
                write(&mut wire, &bytes).await?;
            }
        }
        for output in outputs {
            match output {
                Output::ResponseFrame(bytes) => write(&mut wire, &bytes).await?,
                Output::GraphicsUpdate(rect) => {
                    deadline = None;
                    surface::update(shared, &pixels, rect)?;
                    if !ready {
                        *shared.queue.lock().unwrap() = Some(queue.clone());
                        ready = true;
                        shared.event("ready", "");
                        surface::refresh(shared);
                    }
                }
                Output::PointerHidden => surface::pointer(shared, surface::Pointer::Hidden),
                Output::PointerDefault => surface::pointer(shared, surface::Pointer::Default),
                Output::PointerBitmap(p) => surface::pointer(shared, surface::Pointer::Bitmap(p)),
                Output::PointerPosition { x, y } => surface::position(shared, x, y),
                Output::DeactivateAll => {
                    let mut seq = c.activation_factory.create();
                    let mut buf = WriteBuf::new();
                    let stop = Instant::now() + Duration::from_secs(15);
                    loop {
                        tokio::time::timeout_at(
                            stop,
                            ironrdp_tokio::single_sequence_step(&mut wire, &mut seq, &mut buf),
                        )
                        .await
                        .map_err(|_| Failure::Network)?
                        .map_err(|_| Failure::Protocol)?;
                        match seq.connection_activation_state() {
                            Activation::Finalized {
                                desktop_size,
                                share_id,
                                enable_server_pointer,
                                pointer_software_rendering,
                                static_channel_chunk_size,
                                drawing_orders_color_depth,
                                refresh_rect_support,
                                suppress_output_support,
                                ..
                            } => {
                                if !stage.reactivate(
                                    seq.io_channel_id(),
                                    seq.user_channel_id(),
                                    share_id,
                                    enable_server_pointer,
                                    pointer_software_rendering,
                                    static_channel_chunk_size,
                                ) {
                                    return Err(Failure::Protocol);
                                }
                                stage.set_drawing_orders(
                                    drawing_orders_color_depth
                                        .map(|color_depth| DrawingOrdersConfig { color_depth }),
                                );
                                pixels = image(desktop_size)?;
                                recovery = (refresh_rect_support, suppress_output_support);
                                deadline = Some(Instant::now() + Duration::from_secs(30));
                                break;
                            }
                            Activation::Redirected { .. } => return Err(Failure::Protocol),
                            _ => {}
                        }
                    }
                }
                Output::Terminate(ironrdp::session::GracefulDisconnectReason::Other(_)) => {
                    return Err(Failure::Protocol);
                }
                Output::Terminate(_) => return Ok(()),
                Output::LogonErrors(info) => {
                    use ironrdp::pdu::rdp::session_info::LogonErrorNotificationType as Kind;
                    if matches!(
                        info.error_type,
                        Kind::AccessDenied | Kind::NoPermission | Kind::NtStatus(_)
                    ) {
                        return Err(Failure::Auth);
                    }
                }
                Output::ServerRedirection(_) => return Err(Failure::Protocol),
                _ => {}
            }
        }
    }
}
pub async fn run(shared: Arc<Shared>, login: Login, mut rx: watch::Receiver<Size>) {
    let mut pin = None;
    for n in 0..=5 {
        let mut session = Box::pin(active(&shared, &login, &mut rx, &mut pin));
        let result = tokio::select! {
            biased;
            _=shared.cancel.notified()=>{
                let queue=shared.queue.lock().unwrap().take();
                if let Some(queue)=queue{
                    queue.finish();
                    let _=timeout(Duration::from_millis(300),session).await;
                }
                return
            },
            result=&mut session=>result,
        };
        if shared.closed.load(Ordering::Acquire) {
            return;
        }
        shared.queue.lock().unwrap().take();
        shared.capture.store(0, Ordering::Release);
        shared.frame.lock().unwrap().reset();
        surface::refresh(&shared);
        match result {
            Ok(()) => {
                shared.event("closed", "");
                break;
            }
            Err(e) => {
                if let Some(delay) = e.retry(n) {
                    shared.generation.fetch_add(1, Ordering::AcqRel);
                    shared.event(
                        "retry",
                        format!("网络中断，{} 秒后重新连接（{}/5）", delay.as_secs(), n + 1),
                    );
                    tokio::select! {_=shared.cancel.notified()=>return,_=sleep(delay)=>{}}
                } else {
                    shared.send("failed", e.message().into(), None, Some(e.category()));
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_only_transient_network_failures() {
        assert_eq!(
            (0..6)
                .filter_map(|n| Failure::Network.retry(n).map(|d| d.as_secs()))
                .collect::<Vec<_>>(),
            [1, 2, 4, 8, 16]
        );
        for e in [
            Failure::Auth,
            Failure::Certificate,
            Failure::Protocol,
            Failure::Refused,
            Failure::Render,
        ] {
            assert_eq!(e.retry(0), None)
        }
    }
    #[test]
    fn nla_is_mandatory_and_domain_is_separate() {
        let login = Login {
            host: "::1".into(),
            port: 3389,
            user: "ORG\\user".into(),
            secret: Zeroizing::new("test".into()),
            follow: true,
            clipboard: false,
        };
        let c = config(&login, (800, 600));
        assert!(c.enable_credssp && !c.enable_tls && !c.enable_standard_rdp_security);
        assert_eq!(c.domain.as_deref(), Some("ORG"));
        assert!(
            image(connector::DesktopSize {
                width: 8192,
                height: 8192
            })
            .is_err()
        );
    }
}
