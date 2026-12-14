use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use minisign_verify::{PublicKey, Signature};
use std::{env, fs, process};

fn fail(message: impl AsRef<str>) -> ! {
    eprintln!("Updater verification failed: {}", message.as_ref());
    process::exit(1);
}

fn decode_wrapped_text(value: &str, label: &str) -> String {
    let decoded = BASE64
        .decode(value.trim())
        .unwrap_or_else(|error| fail(format!("invalid base64 {label}: {error}")));
    String::from_utf8(decoded)
        .unwrap_or_else(|error| fail(format!("invalid UTF-8 {label}: {error}")))
}

fn signed_packaging_config(public_key: &str) -> Result<serde_json::Value, &'static str> {
    // Tauri's bundler decodes the exact configuration value. The decoded
    // document must include the minisign comment and encoded key lines.
    let decoded = BASE64
        .decode(public_key)
        .map_err(|_| "expected an unbroken base64-wrapped minisign public key")?;
    let document =
        std::str::from_utf8(&decoded).map_err(|_| "the decoded public key must be UTF-8")?;
    if !document.lines().next().is_some_and(|line| {
        line.strip_prefix("untrusted comment: ")
            .is_some_and(|comment| !comment.trim().is_empty())
    }) {
        return Err("the decoded public key is missing its minisign comment");
    }
    PublicKey::decode(document).map_err(|_| "the decoded minisign key is invalid")?;
    Ok(serde_json::json!({
        "bundle": { "createUpdaterArtifacts": "v1Compatible" },
        "plugins": { "updater": { "pubkey": public_key } }
    }))
}

fn main() {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if let [command, output] = arguments.as_slice() {
        if command == "--write-packaging-config" {
            let public_key = env::var("PIMP_UPDATER_PUBLIC_KEY")
                .unwrap_or_else(|_| fail("PIMP_UPDATER_PUBLIC_KEY is required"));
            let config = signed_packaging_config(&public_key).unwrap_or_else(|error| fail(error));
            fs::write(output, config.to_string())
                .unwrap_or_else(|error| fail(format!("cannot write packaging config: {error}")));
            return;
        }
    }
    if arguments.len() != 4 {
        fail("usage: verify_update <payload> <signature> <public-key> <version>");
    }

    let payload = fs::read(&arguments[0])
        .unwrap_or_else(|error| fail(format!("cannot read update payload: {error}")));
    let signature_wrapper = fs::read_to_string(&arguments[1])
        .unwrap_or_else(|error| fail(format!("cannot read update signature: {error}")));
    let public_key_text = decode_wrapped_text(&arguments[2], "public key");
    let signature_text = decode_wrapped_text(&signature_wrapper, "signature");
    let public_key = PublicKey::decode(&public_key_text)
        .unwrap_or_else(|error| fail(format!("invalid minisign public key: {error}")));
    let signature = Signature::decode(&signature_text)
        .unwrap_or_else(|error| fail(format!("invalid minisign signature: {error}")));
    public_key
        .verify(&payload, &signature, true)
        .unwrap_or_else(|error| fail(format!("signature does not match payload: {error}")));

    let signed_version = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    if signed_version != Some(arguments[3].as_str()) {
        fail(format!(
            "signed version {:?} does not match manifest version {}",
            signed_version, arguments[3]
        ));
    }

    println!("Updater payload signature and signed version are valid.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_key() -> String {
        let mut key = [0; 42];
        key[..2].copy_from_slice(b"Ed");
        BASE64.encode(key)
    }

    #[test]
    fn packaging_keeps_the_runtime_key_and_legacy_nsis_artifact_format() {
        let wrapped = BASE64.encode(format!(
            "untrusted comment: synthetic test public key\n{}\n",
            fixture_key()
        ));
        let config = signed_packaging_config(&wrapped).unwrap();
        assert_eq!(config["plugins"]["updater"]["pubkey"], wrapped);
        assert_eq!(config["bundle"]["createUpdaterArtifacts"], "v1Compatible");
    }

    #[test]
    fn packaging_rejects_empty_keys_missing_comments_and_wrong_encoding() {
        let raw_document = format!("untrusted comment: fixture\n{}\n", fixture_key());
        for invalid in [
            String::new(),
            fixture_key(),
            raw_document,
            BASE64.encode("untrusted comment: fixture\ninvalid\n"),
            format!("{}\n", BASE64.encode("untrusted comment: fixture\n")),
        ] {
            assert!(signed_packaging_config(&invalid).is_err());
        }
    }
}
