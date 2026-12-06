//! Entry point.
//!
//!   b108gl-local          -> on-target self-test (miio codec known-answer test)
//!   b108gl-local daemon   -> production local-control daemon:
//!                            MIOT on :54322/:54323 + HTTP UI/API on :80
//!                            (B108GL_HTTP overrides the HTTP bind address)

use b108gl_local::codec::MiioCodec;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.get(1).map(String::as_str) == Some("daemon") {
        let http = std::env::var("B108GL_HTTP").unwrap_or_else(|_| "0.0.0.0:80".to_string());
        if let Err(e) = b108gl_local::daemon::run(&["127.0.0.1:54322", "127.0.0.1:54323"], &http) {
            eprintln!("daemon error: {e}");
            std::process::exit(1);
        }
        return;
    }

    selftest();
}

fn selftest() {
    println!(
        "b108gl-local {} — self-test ({}/{})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    // Arbitrary token/did — the self-test only verifies the codec round-trips
    // (encrypt -> decrypt -> checksum). No real device credentials live here;
    // the daemon loads the real token at runtime.
    let token = *b"0123456789abcdef";
    let did = 0x1234_5678u32;
    let codec = MiioCodec::new(token);
    let plaintext = br#"{"id":1,"method":"props","params":{"battery":95}}"#;
    let packet = codec.encode(Some(plaintext), did, 0);

    let mut codec2 = codec.clone();
    let decoded = codec2.decode(&packet).expect("packet must decode");
    let ok = decoded.checksum_ok
        && decoded.device_id == did
        && decoded.payload.as_deref() == Some(&plaintext[..]);

    println!("codec KAT: {}", if ok { "PASS" } else { "FAIL" });
    std::process::exit(if ok { 0 } else { 1 });
}
