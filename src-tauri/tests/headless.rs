#![cfg(unix)]

use axum::{
    body::{Body, Bytes},
    http::{header, StatusCode},
    response::Response,
    routing::post,
    Router,
};
use rusqlite::{params, Connection};
use std::{
    process::{Child, Command, Stdio},
    time::Duration,
};

fn command(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agenthub"));
    command
        .arg("--headless")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("NO_COLOR", "1");
    command
}

fn setup(home: &std::path::Path, port: u16, upstream_port: u16) {
    let empty = command(home).output().unwrap();
    assert!(!empty.status.success());
    assert!(String::from_utf8_lossy(&empty.stderr).contains("No enabled applications"));
    let db = Connection::open(home.join(".agenthub/agenthub.db")).unwrap();
    db.execute("INSERT INTO providers(id,name,kind,base_url,default_model,is_default,prefix) VALUES('p','Local','compatible',?1,'test-model',1,'local')", params![format!("http://127.0.0.1:{upstream_port}/v1")]).unwrap();
    db.execute(
        "INSERT INTO anonymous_providers(provider_id) VALUES('p')",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO applications(id,name,port,api_key,provider_id,enabled) VALUES('a','Editor',?1,'private-client-key','p',1)", params![port]).unwrap();
}

struct Process(Option<Child>);
impl Drop for Process {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[tokio::test]
async fn headless_runs_logs_requests_and_stops_without_a_display() {
    let home = tempfile::tempdir().unwrap();
    let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = upstream.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let app = Router::new().route("/v1/chat/completions", post(|body: Bytes| async move {
            if body.windows(4).any(|w| w == b"slow") {
                let stream = async_stream::stream! {
                    loop {
                        yield Ok::<_, std::io::Error>(Bytes::from_static(b"data: {\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2}}\n\n"));
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                };
                Response::builder().header(header::CONTENT_TYPE, "text/event-stream").body(Body::from_stream(stream)).unwrap()
            } else if body.windows(6).any(|w| w == b"stream") {
                Response::builder().header(header::CONTENT_TYPE, "text/event-stream").body(Body::from("data: {\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n")).unwrap()
            } else {
                Response::builder().header(header::CONTENT_TYPE, "application/json").body(Body::from(r#"{"usage":{"prompt_tokens":12,"completion_tokens":7},"response":"private-response"}"#)).unwrap()
            }
        }));
        axum::serve(upstream, app).await.unwrap();
    });
    let port_probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = port_probe.local_addr().unwrap().port();
    drop(port_probe);
    setup(home.path(), port, upstream_port);
    let mut process = Process(Some(
        command(home.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions?private-query");
    let response = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match client.post(&url).bearer_auth("private-client-key").json(&serde_json::json!({"model":"test-model","messages":[],"prompt":"private-prompt"})).send().await {
                Ok(response) => break response,
                Err(_) => tokio::time::sleep(Duration::from_millis(30)).await,
            }
        }
    }).await.expect("headless did not start");
    assert_eq!(response.status(), StatusCode::OK);
    response.bytes().await.unwrap();
    let streaming = client
        .post(&url)
        .bearer_auth("private-client-key")
        .json(&serde_json::json!({"model":"test-model","messages":[],"stream":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(streaming.status(), StatusCode::OK);
    streaming.bytes().await.unwrap();
    let mut slow = client
        .post(&url)
        .bearer_auth("private-client-key")
        .json(&serde_json::json!({"model":"test-model","messages":[],"stream":true,"slow":true}))
        .send()
        .await
        .unwrap();
    assert!(slow.chunk().await.unwrap().is_some());
    drop(slow);
    tokio::time::sleep(Duration::from_millis(250)).await;
    let unauthorized = client
        .post(&url)
        .bearer_auth("bad-key")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    unauthorized.bytes().await.unwrap();
    let unsupported = client
        .get(format!(
            "http://127.0.0.1:{port}/private-path?private-query"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(unsupported.status(), StatusCode::NOT_FOUND);
    unsupported.bytes().await.unwrap();
    let denied = client
        .post(&url)
        .bearer_auth("private-client-key")
        .json(&serde_json::json!({"model":"private-denied-model"}))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    denied.bytes().await.unwrap();
    let second = command(home.path()).output().unwrap();
    assert!(!second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("instance lock"));
    let mut in_flight = client
        .post(&url)
        .bearer_auth("private-client-key")
        .json(&serde_json::json!({"model":"test-model","messages":[],"stream":true,"slow":true}))
        .send()
        .await
        .unwrap();
    assert!(in_flight.chunk().await.unwrap().is_some());
    assert!(Command::new("kill")
        .args(["-TERM", &process.0.as_ref().unwrap().id().to_string()])
        .status()
        .unwrap()
        .success());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        process.0.as_mut().unwrap().try_wait().unwrap().is_none(),
        "shutdown did not wait for the in-flight stream"
    );
    drop(in_flight);
    let child = process.0.take().unwrap();
    let output = tokio::task::spawn_blocking(move || child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let log = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "Listening: Editor",
        "START",
        "OK",
        "ERROR",
        "Local/test-model",
        "12 in  7 out",
        "4 in  2 out",
        "— in  — out",
        "authentication_error",
        "unsupported_endpoint",
        "cancelled",
        "out tok/s",
    ] {
        assert!(log.contains(expected), "missing {expected}: {log}");
    }
    for secret in [
        "private-client-key",
        "private-prompt",
        "private-response",
        "private-query",
        "private-path",
        "private-denied-model",
        "bad-key",
        "\x1b",
    ] {
        assert!(!log.contains(secret), "leaked {secret}: {log}");
    }
    server.abort();
}

#[test]
fn occupied_endpoint_fails_without_remaining_running() {
    let home = tempfile::tempdir().unwrap();
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let first_port = probe.local_addr().unwrap().port();
    drop(probe);
    setup(home.path(), first_port, 1);
    let db = Connection::open(home.path().join(".agenthub/agenthub.db")).unwrap();
    db.execute("INSERT INTO applications(id,name,port,api_key,provider_id,enabled) VALUES('b','Z second',?1,'secret','p',1)", params![occupied.local_addr().unwrap().port()]).unwrap();
    drop(db);
    let output = command(home.path()).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Could not start endpoint"));
    assert!(std::net::TcpListener::bind(("127.0.0.1", first_port)).is_ok());
}

#[tokio::test]
async fn custom_profiles_run_concurrently_with_separate_models_and_statistics() {
    let home = tempfile::tempdir().unwrap();
    let work_probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let personal_probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let work_port = work_probe.local_addr().unwrap().port();
    let personal_port = personal_probe.local_addr().unwrap().port();
    let mut profiles = Vec::new();
    for (name, port) in [("work", work_port), ("personal", personal_port)] {
        let config = home.path().join(format!("{name}.toml"));
        std::fs::write(&config, format!("[storage]\ndata_directory = '{name}'\n")).unwrap();
        let empty = command(home.path())
            .arg("--config")
            .arg(&config)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&empty.stderr).contains("No enabled applications"));
        let db = Connection::open(home.path().join(name).join("agenthub.db")).unwrap();
        // Deliberately reuse provider/application IDs across folders.
        db.execute("INSERT INTO providers(id,name,kind,base_url,default_model,is_default,prefix) VALUES('p',?1,'compatible','http://127.0.0.1:1/v1',?2,1,'local')", params![name, format!("{name}-model")]).unwrap();
        db.execute(
            "INSERT INTO anonymous_providers(provider_id) VALUES('p')",
            [],
        )
        .unwrap();
        db.execute("INSERT INTO applications(id,name,port,api_key,provider_id,enabled) VALUES('a',?1,?2,'client-key','p',1)", params![name, port]).unwrap();
        profiles.push((name, port, config));
    }
    drop(work_probe);
    drop(personal_probe);
    let mut processes = profiles
        .iter()
        .map(|(_, _, config)| {
            Process(Some(
                command(home.path())
                    .arg("--config")
                    .arg(config)
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap(),
            ))
        })
        .collect::<Vec<_>>();
    let client = reqwest::Client::new();
    for ((name, port, config), process) in profiles.iter().zip(&mut processes) {
        let response = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match client
                    .get(format!("http://127.0.0.1:{port}/v1/models"))
                    .bearer_auth("client-key")
                    .send()
                    .await
                {
                    Ok(response) => break response,
                    Err(_) => {
                        assert!(
                            process.0.as_mut().unwrap().try_wait().unwrap().is_none(),
                            "profile exited before listening"
                        );
                        tokio::time::sleep(Duration::from_millis(30)).await;
                    }
                }
            }
        })
        .await
        .expect("profile did not start");
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["data"][0]["id"], format!("{name}-model"));
        let duplicate = command(home.path())
            .arg("--config")
            .arg(config)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&duplicate.stderr).contains("instance lock"));
    }
    assert_ne!(
        std::fs::read_to_string(home.path().join("work/.profile-id")).unwrap(),
        std::fs::read_to_string(home.path().join("personal/.profile-id")).unwrap(),
    );
    for process in &processes {
        assert!(Command::new("kill")
            .args(["-TERM", &process.0.as_ref().unwrap().id().to_string()])
            .status()
            .unwrap()
            .success());
    }
    for process in &mut processes {
        let child = process.0.take().unwrap();
        let output = tokio::task::spawn_blocking(move || child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for (name, _, _) in &profiles {
        let db = Connection::open(home.path().join(name).join("agenthub.db")).unwrap();
        let requests: i64 = db
            .query_row("SELECT COUNT(*) FROM requests", [], |row| row.get(0))
            .unwrap();
        assert_eq!(requests, 1);
    }
    assert!(!home.path().join(".agenthub").exists());
}
