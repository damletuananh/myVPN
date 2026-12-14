use std::net::Ipv4Addr;

use simplevpn_core::auth::{generate_access_key, is_admin_key};
use simplevpn_core::config::{ClientConfig, DEFAULT_SERVER_ENDPOINT, TunnelMode};
use simplevpn_core::crypto::{ReplayWindow, TunnelCipher, constant_time_eq};
use simplevpn_core::error::CoreError;
use simplevpn_core::protocol::{
    DATA_HEADER_LEN, HandshakeRequest, HandshakeResponse, MAGIC_BYTES, PACKET_TYPE_DATA,
    PROTOCOL_VERSION, STATUS_SUCCESS, decode_data_header, encode_data_header,
};

#[test]
fn handshake_request_encode_decode_round_trip() {
    let original =
        HandshakeRequest::new("pr4da-live-testuser1234567890abcdef", 1234567890123456789);
    let encoded = original.encode().expect("encode handshake request");
    assert_eq!(&encoded[0..4], &MAGIC_BYTES);
    assert_eq!(encoded[4], PROTOCOL_VERSION);

    let decoded = HandshakeRequest::decode(&encoded).expect("decode handshake request");
    assert_eq!(decoded, original);
}

#[test]
fn handshake_response_encode_decode_round_trip() {
    let original = HandshakeResponse {
        status: STATUS_SUCCESS,
        session_id: 42,
        assigned_ip: Ipv4Addr::new(10, 77, 0, 2),
        subnet_mask: Ipv4Addr::new(255, 255, 255, 0),
        server_nonce: 9876543210987654321,
    };

    let encoded = original.encode();
    let decoded = HandshakeResponse::decode(&encoded).expect("decode handshake response");
    assert_eq!(decoded, original);
}

#[test]
fn tunnel_cipher_encrypt_decrypt_round_trip() {
    let cipher = TunnelCipher::from_access_key("pr4da-master-testadmin1234567890abcdef")
        .expect("init cipher");

    for (idx, size) in [1usize, 16, 64, 512, 1400].into_iter().enumerate() {
        let plaintext: Vec<u8> = (0..size).map(|i| ((i * 31 + idx) & 0xFF) as u8).collect();
        let ad = b"header-ad-v1";
        let seq = (idx + 1) as u64;

        let encrypted = cipher.encrypt(seq, &plaintext, ad).expect("encrypt");
        let decrypted = cipher.decrypt(seq, &encrypted, ad).expect("decrypt");
        assert_eq!(decrypted, plaintext);

        // Also validate zero-alloc path matches allocating path byte-for-byte
        let mut out_enc = [0u8; 2048];
        let enc_len = cipher
            .encrypt_into(seq, &plaintext, ad, &mut out_enc)
            .expect("encrypt_into");
        assert_eq!(&out_enc[..enc_len], &encrypted[..]);

        let mut out_dec = [0u8; 2048];
        let dec_len = cipher
            .decrypt_into(seq, &out_enc[..enc_len], ad, &mut out_dec)
            .expect("decrypt_into");
        assert_eq!(&out_dec[..dec_len], &plaintext[..]);
    }
}

#[test]
fn tunnel_cipher_tampered_tag_or_ad_fails() {
    let cipher = TunnelCipher::from_access_key("pr4da-live-abcdef1234567890").expect("cipher");
    let plaintext = b"Sample confidential game packet";
    let ad = [0x01u8, 0x02];
    let seq = 100u64;

    let mut ciphertext = cipher.encrypt(seq, plaintext, &ad).expect("encrypt");
    let last = ciphertext.len() - 1;
    ciphertext[last] ^= 0xFF;

    assert!(matches!(
        cipher.decrypt(seq, &ciphertext, &ad),
        Err(CoreError::DecryptionFailed)
    ));

    let valid = cipher.encrypt(seq, plaintext, &ad).expect("encrypt");
    assert!(matches!(
        cipher.decrypt(seq + 1, &valid, &ad),
        Err(CoreError::DecryptionFailed)
    ));
    assert!(matches!(
        cipher.decrypt(seq, &valid, b"wrong-ad"),
        Err(CoreError::DecryptionFailed)
    ));
    assert!(matches!(
        cipher.decrypt(seq, &[1, 2, 3], &ad),
        Err(CoreError::ShortPacket)
    ));
}

#[test]
fn data_header_round_trip() {
    let mut header = [0u8; DATA_HEADER_LEN];
    encode_data_header(PACKET_TYPE_DATA, 0x1234, 0x0102030405060708, &mut header);
    let (ptype, sess, seq) = decode_data_header(&header).expect("decode header");
    assert_eq!(ptype, PACKET_TYPE_DATA);
    assert_eq!(sess, 0x1234);
    assert_eq!(seq, 0x0102030405060708);
}

#[test]
fn config_defaults_and_pascal_case_compat() {
    let cfg = ClientConfig::default();
    assert_eq!(cfg.server_endpoint, DEFAULT_SERVER_ENDPOINT);
    assert_eq!(cfg.mode, TunnelMode::FullTunnel);
    assert!(!cfg.custom_apps.is_empty());

    let legacy_json = r#"{
        "ServerEndpoint": "1.2.3.4:51820",
        "AccessKey": "uRZX2MO66nYp",
        "Mode": 1,
        "IsAdminMode": true,
        "Theme": "Light"
    }"#;
    let mut parsed: ClientConfig = serde_json::from_str(legacy_json).expect("parse legacy json");
    parsed.sanitize_admin_flag();
    assert_eq!(parsed.server_endpoint, "1.2.3.4:51820");
    assert_eq!(parsed.access_key, "uRZX2MO66nYp");
    assert_eq!(parsed.mode, TunnelMode::CustomApp);
    assert!(!parsed.is_admin_mode);

    assert!(ClientConfig::validate_endpoint("138.2.78.202:51820").is_ok());
    assert!(ClientConfig::validate_endpoint("invalid-endpoint").is_err());
    assert!(ClientConfig::validate_endpoint(":51820").is_err());
    assert!(ClientConfig::validate_endpoint("1.2.3.4:0").is_err());
}

#[test]
fn admin_prefix_and_key_generation() {
    assert!(is_admin_key(
        "pr4da-master-fe826e5e8ebfb5d9155ea4c471ca48cf",
        None
    ));
    assert!(is_admin_key("simple-master-abc", None));
    assert!(is_admin_key("custom-secret", Some("custom-secret")));
    assert!(!is_admin_key("pr4da-live-1234", None));
    assert!(!is_admin_key("uRZX2MO66nYp", None));
    assert!(!is_admin_key("", None));

    let k1 = generate_access_key(12);
    let k2 = generate_access_key(12);
    assert_eq!(k1.len(), 12);
    assert_eq!(k2.len(), 12);
    assert_ne!(k1, k2);
    assert!(k1.chars().all(|c| c.is_ascii_alphanumeric()));
}

#[test]
fn replay_window_and_constant_time_eq_behave_safely() {
    assert!(constant_time_eq(
        "simple-master-secret",
        "simple-master-secret"
    ));
    assert!(!constant_time_eq(
        "simple-master-secret",
        "simple-master-secreX"
    ));
    assert!(!constant_time_eq("short", "much-longer-secret"));

    let mut win = ReplayWindow::new();
    assert!(!win.would_accept(0));
    assert!(!win.accept(0));

    assert!(win.accept(1));
    assert!(!win.accept(1)); // duplicate replay rejected

    assert!(win.accept(5));
    assert!(win.accept(3)); // out-of-order within window accepted once
    assert!(!win.accept(3)); // duplicate rejected

    // Large jump clears old window cleanly
    assert!(win.accept(100));
    assert!(!win.would_accept(36)); // older than 64 packets behind 100
    assert!(win.would_accept(37)); // exactly at window boundary (100 - 37 = 63 < 64)
}
