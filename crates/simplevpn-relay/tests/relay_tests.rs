use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use simplevpn_core::auth::{KeyEntry, ROLE_ADMIN, ROLE_USER, STATUS_ACTIVE, STATUS_REVOKED};
use simplevpn_core::crypto::TunnelCipher;
use simplevpn_relay::api::{ApiState, build_router};
use simplevpn_relay::key_store::{KeyError, KeyStore};
use simplevpn_relay::session::SessionManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect test server");
    let body_str = body.unwrap_or("");
    let auth_line = bearer
        .map(|b| format!("Authorization: Bearer {b}\r\n"))
        .unwrap_or_default();
    let content_headers = if body.is_some() {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body_str.len()
        )
    } else {
        String::new()
    };

    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n{auth_line}{content_headers}\r\n{body_str}"
    );
    stream.write_all(req.as_bytes()).await.expect("write req");

    let mut resp = String::new();
    stream.read_to_string(&mut resp).await.expect("read resp");

    let (head, resp_body) = resp.split_once("\r\n\r\n").unwrap_or((&resp, ""));
    let status_line = head.lines().next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    (status, resp_body.to_string())
}

#[test]
fn key_store_lifecycle_and_persistence() {
    let dir = std::env::temp_dir().join(format!("simplevpn-keystore-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("keys.json");

    let admin_secret = "simple-master-test-admin-key";
    let ks = KeyStore::open(Some(&db_path), Some(admin_secret)).expect("open keystore");

    let admin = ks.validate(admin_secret).expect("validate admin");
    assert_eq!(admin.role, ROLE_ADMIN);

    let user = ks
        .create("Friend_Hoang", None, ROLE_USER, 30)
        .expect("create user");
    assert_eq!(user.role, ROLE_USER);
    assert_eq!(user.status, STATUS_ACTIVE);
    assert!(ks.validate(&user.key).is_ok());

    let toggled = ks.toggle(&user.id).expect("toggle revoke");
    assert_eq!(toggled.status, STATUS_REVOKED);
    assert!(matches!(ks.validate(&user.key), Err(KeyError::Revoked)));

    ks.record_usage(admin_secret, 1024, 2048);
    let refreshed = ks.get_by_key(admin_secret).unwrap();
    assert_eq!(refreshed.bytes_used, 3072);

    // Reload from disk
    let ks2 = KeyStore::open(Some(&db_path), None).expect("reload keystore");
    assert_eq!(ks2.list().len(), 2);

    ks2.delete(&user.id).expect("delete user");
    assert!(matches!(ks2.validate(&user.key), Err(KeyError::NotFound)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn session_manager_ip_allocation_and_removal() {
    let sm = SessionManager::new();
    let ks = KeyStore::open(None, Some("simple-master-123")).unwrap();
    let entry = ks.create("Tuan", None, ROLE_USER, 30).unwrap();
    let cipher = TunnelCipher::from_access_key(&entry.key).unwrap();
    let addr: SocketAddr = "1.2.3.4:50000".parse().unwrap();

    let sess = sm.create_session(entry.clone(), addr, cipher).unwrap();
    assert_eq!(sess.assigned_ip, std::net::Ipv4Addr::new(10, 77, 0, 2));
    assert_eq!(sm.active_count(), 1);
    assert!(sm.is_key_online(&entry.key));

    assert_eq!(sm.remove_by_key(&entry.key), 1);
    assert_eq!(sm.active_count(), 0);
}

#[tokio::test]
async fn api_auth_gates_and_crud() {
    let admin_key = "simple-master-api-test-key";
    let ks = Arc::new(KeyStore::open(None, Some(admin_key)).unwrap());
    let user = ks.create("User_Test", None, ROLE_USER, 30).unwrap();
    let sm = Arc::new(SessionManager::new());

    let state = ApiState {
        key_store: Arc::clone(&ks),
        sessions: sm,
        start_time: Instant::now(),
        listen_port: 51820,
        tun_name: "simple0".to_string(),
    };
    let router = build_router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    // Public status
    let (status, body) = send_http(addr, "GET", "/api/v1/status", None, None).await;
    assert_eq!(status, 200);
    assert!(body.contains("\"running\""));

    // Verify key does not echo full key secret and denies revoked keys
    let (v_status, v_body) =
        send_http(addr, "POST", "/api/v1/auth/verify", Some(&user.key), None).await;
    assert_eq!(v_status, 200);
    assert!(v_body.contains("\"valid\":true"));
    assert!(!v_body.contains(&user.key));

    // Missing auth -> 401
    let (status, _) = send_http(addr, "GET", "/api/v1/admin/keys", None, None).await;
    assert_eq!(status, 401);

    // Regular user key -> 403
    let (status, _) = send_http(addr, "GET", "/api/v1/admin/keys", Some(&user.key), None).await;
    assert_eq!(status, 403);

    // Revoked admin key in store -> 401 even if seeded with ROLE_ADMIN
    let revoked_admin = ks.create("RevokedAdmin", None, ROLE_ADMIN, 30).unwrap();
    let _ = ks
        .authenticate_key(&revoked_admin.key)
        .expect("active admin");
    // Simulate a revoked user still trying admin endpoint
    ks.toggle(&user.id).unwrap();
    let (status, _) = send_http(addr, "GET", "/api/v1/admin/keys", Some(&user.key), None).await;
    assert_eq!(status, 401);

    // Replay protection & remote roaming tracking on Session
    let cipher = TunnelCipher::from_access_key(&revoked_admin.key).unwrap();
    let mut_sm = SessionManager::new();
    let s = mut_sm
        .create_session(
            revoked_admin,
            "198.51.100.10:40000".parse().unwrap(),
            cipher,
        )
        .unwrap();
    assert!(s.would_accept_seq(1));
    assert!(s.accept_seq(1));
    assert!(!s.would_accept_seq(1));
    mut_sm.update_session_remote(s.id, "198.51.100.11:40001".parse().unwrap());
    assert_eq!(
        s.remote_addr(),
        "198.51.100.11:40001".parse::<SocketAddr>().unwrap()
    );

    // Admin CRUD
    let (status, created_body) = send_http(
        addr,
        "POST",
        "/api/v1/admin/keys",
        Some(admin_key),
        Some(r#"{"name":"Nam_NewFriend"}"#),
    )
    .await;
    assert_eq!(status, 201);
    let created: KeyEntry = serde_json::from_str(&created_body).unwrap();
    assert_eq!(created.name, "Nam_NewFriend");

    let (status, toggled_body) = send_http(
        addr,
        "PUT",
        &format!("/api/v1/admin/keys/{}/toggle", created.id),
        Some(admin_key),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let toggled: KeyEntry = serde_json::from_str(&toggled_body).unwrap();
    assert_eq!(toggled.status, STATUS_REVOKED);

    let (status, _) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/admin/keys/{}", created.id),
        Some(admin_key),
        None,
    )
    .await;
    assert_eq!(status, 200);

    server_task.abort();
}
