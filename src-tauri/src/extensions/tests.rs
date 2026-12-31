use super::*;
#[test]
fn directory_search_and_escape() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("manuals");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(root.path().join("outside"), "private").unwrap();
    std::fs::write(dir.join("a.txt"), "hello\n设备").unwrap();
    assert_eq!(lookup(&dir, "设备", None, 0).unwrap()["hits"][0]["line"], 2);
    assert_eq!(lookup(&dir, "", Some("a.txt"), 1).unwrap()["text"], "设备");
    assert!(lookup(&dir, "", Some("../outside"), 0).is_err())
}
#[test]
fn roundtrip_protected_state() {
    let data = shellmind_core::config::seal_agent_state("test-记忆").unwrap();
    assert_eq!(
        shellmind_core::config::read_agent_state(&data).unwrap(),
        "test-记忆"
    )
}
#[tokio::test]
async fn loopback_mcp_tools() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut transport = Transport::new(Config {
        kind: "http".into(),
        address: format!("http://{}/mcp", listener.local_addr().unwrap()),
        ..Default::default()
    })
    .unwrap();
    let server = std::thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let mut bytes = [0; 4096];
        let count = stream.read(&mut bytes).unwrap();
        assert!(String::from_utf8_lossy(&bytes[..count]).starts_with("POST /mcp "));
        let body = "data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"tools\":[]}}\n\n";
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap()
    });
    let result = transport
        .exchange(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .await
        .unwrap();
    assert_eq!(result["tools"], json!([]));
    server.join().unwrap()
}
#[tokio::test]
async fn installed_python_sdk_and_stdio() {
    let Ok(path) = python_path("") else { return };
    let info = python_info(path.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert!(info["version"].as_str().unwrap().starts_with("Python 3."));
    assert!(python_info("missing-python.exe".into()).await.is_err());
    let mut t = Transport::new(Config {
        kind: "python".into(),
        ..Default::default()
    })
    .unwrap();
    let mut event=t.exchange(json!({"sessions":["SW1"],"script":"from shellmind import task\nfor i in range(100):\n    task.target('SW1').execute('display clock')"})).await.unwrap();
    for i in 1..=100 {
        assert_eq!(event["kind"], "execute", "{event}");
        assert_eq!(event["name"], "SW1");
        event=t.exchange(json!({"value":{"commandId":i,"status":"completed","output":"ok","outcome":"succeeded"}})).await.unwrap();
    }
    assert_eq!(event["kind"], "done");
    let mut t=Transport::new(Config{kind:"stdio".into(),address:path.to_string_lossy().into_owned(),args:vec!["-I".into(),"-u".into(),"-c".into(),"import json; req=json.loads(input()); print(json.dumps(dict(jsonrpc='2.0',id=req['id'],result={'ok':True})))".into()],..Default::default()}).unwrap();
    assert_eq!(
        t.exchange(json!({"id":1,"method":"initialize"}))
            .await
            .unwrap()["ok"],
        true
    );
}
