use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;
use std::{
    cell::RefCell,
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

const FILE: &[u8] = b"MZ portable test file";

fn signed(keys: &Ed25519KeyPair, version: &str) -> Vec<u8> {
    let payload = json!({
        "version": version, "notes": "新版",
        "portable": { "size": FILE.len(), "sha256": hex::encode(digest::digest(&digest::SHA256, FILE)) },
        "setup": { "size": 1, "sha256": "ab".repeat(32) }
    }).to_string();
    let signature = keys.sign(payload.as_bytes());
    serde_json::to_vec(&json!({"payload": payload, "signature": hex::encode(signature)})).unwrap()
}

#[test]
fn invalid_signatures_unstable_versions_and_downgrades_are_rejected() {
    let keys = Ed25519KeyPair::from_seed_unchecked(&[11; 32]).unwrap();
    let key = keys.public_key().as_ref();
    let bytes = signed(&keys, "0.1.10");
    let modified = String::from_utf8(bytes.clone())
        .unwrap()
        .replace("0.1.10", "1.1.10");
    assert!(verify_manifest(modified.as_bytes(), key).is_err());
    assert!(verify_manifest(&bytes, &[0; 32]).is_err());
    assert!(verify_manifest(&signed(&keys, "0.2.0-rc.1"), key).is_err());
    assert!(verify_manifest(&signed(&keys, "0.2.0+build"), key).is_err());
    for (current, expected) in [("0.1.9", true), ("0.1.10", false), ("0.2.0", false)] {
        let candidate = verify_manifest(&bytes, key).unwrap();
        assert_eq!(
            select_update(
                &Version::parse(current).unwrap(),
                0,
                candidate,
                Path::new("test.exe")
            )
            .is_some(),
            expected
        );
    }
}

// Bind a single-use HTTP fixture to loopback. Production always uses the HTTPS-only client.
fn serve(path: &'static str, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let expected = format!("GET /{RELEASES}/{path} HTTP/1.1\r\n");
        if line != expected {
            return;
        }
        loop {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(&body);
    });
    base
}

#[test]
fn mirrors_recover_from_html_stale_metadata_and_corrupt_packages() {
    tauri::async_runtime::block_on(async {
        let client = Client::builder().no_proxy().build().unwrap();
        let keys = Ed25519KeyPair::from_seed_unchecked(&[21; 32]).unwrap();
        let key = keys.public_key().as_ref();
        let path = "latest/download/wuji-update.json";
        let urls = [
            serve(path, b"<html>error</html>".to_vec()),
            serve(path, signed(&keys, "0.1.2")),
            serve(path, signed(&keys, "0.1.4")),
            serve(path, vec![1; MANIFEST_LIMIT + 1]),
        ];
        let routes = [
            ("Direct", &*urls[0]),
            ("A", &*urls[1]),
            ("B", &*urls[2]),
            ("C", &*urls[3]),
        ];
        let (index, manifest) = find_manifest(&client, None, key, &routes).await.unwrap();
        assert_eq!(index, 2);
        let update = select_update(
            &Version::new(0, 1, 3),
            index,
            manifest,
            Path::new("test.exe"),
        )
        .unwrap();
        assert_eq!(update.size, FILE.len());
        let path = "download/v0.1.4/wuji-shadow-box-simulator-0.1.4-x64-portable.exe";
        let direct = serve(path, vec![0; FILE.len() - 1]);
        let mirror_a = serve(path, FILE.to_vec());
        let mirror_b = serve(path, vec![0; FILE.len()]);
        let routes = [("Direct", &*direct), ("A", &*mirror_a), ("B", &*mirror_b)];
        let attempts = RefCell::new(vec![]);
        let bytes = download(&client, &update, &routes, |p| {
            if p.percent == 0 {
                attempts.borrow_mut().push(p.route);
            }
        })
        .await
        .unwrap();
        assert_eq!(attempts.into_inner(), ["B", "Direct", "A"]);
        assert_eq!(bytes, FILE);
    });
}

#[test]
fn pinned_version_rejects_mismatched_signed_manifest() {
    tauri::async_runtime::block_on(async {
        let keys = Ed25519KeyPair::from_seed_unchecked(&[22; 32]).unwrap();
        let url = serve("download/v0.1.5/wuji-update.json", signed(&keys, "0.1.4"));
        let client = Client::builder().no_proxy().build().unwrap();
        let version = Version::new(0, 1, 5);
        assert!(find_manifest(
            &client,
            Some(&version),
            keys.public_key().as_ref(),
            &[("Direct", &url)]
        )
        .await
        .is_err());
    });
}

#[test]
#[ignore = "run after pnpm release:prepare"]
fn verify_release_bundle() {
    let version = env!("CARGO_PKG_VERSION");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/release/github")
        .join(format!("v{version}"));
    let envelope = fs::read(dir.join("wuji-update.json")).unwrap();
    assert!(envelope.len() <= MANIFEST_LIMIT);
    let key = hex::decode(PUBLIC_KEY.trim()).unwrap();
    let manifest = verify_manifest(&envelope, &key).unwrap();
    assert_eq!(manifest.version.to_string(), version);
    for (kind, artifact) in [("portable", manifest.portable), ("setup", manifest.setup)] {
        let mut bytes = fs::read(dir.join(format!(
            "wuji-shadow-box-simulator-{version}-x64-{kind}.exe"
        )))
        .unwrap();
        artifact.verify(&bytes).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        assert!(artifact.verify(&bytes).is_err());
    }
}

#[test]
#[ignore = "requires GitHub network access"]
fn check_live_github_release() {
    tauri::async_runtime::block_on(async {
        let client = client().unwrap();
        let latest = latest_version(&client).await.unwrap();
        println!("Latest GitHub release: v{latest}");
        if latest >= Version::new(0, 1, 3) {
            let key = hex::decode(PUBLIC_KEY.trim()).unwrap();
            let (route, manifest) = find_manifest(&client, Some(&latest), &key, ROUTES)
                .await
                .unwrap();
            assert_eq!(manifest.version, latest);
            println!("Verified v{latest} via {}", ROUTES[route].0);
        }
    });
}
