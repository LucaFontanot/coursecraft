//! Regression tests for LTI 1.3 ID token validation and JWK selection.

use coursecraft_lti::{LtiError, ToolConfig, jwt, tool_jwks, validate_message};
use serde_json::{Value, json};

const TEST_KEY: &[u8] = include_bytes!("fixtures/test_key.pk8");
const NOW: i64 = 1_999_999_100;
const NONCE: &str = "nonce-token-validation";

fn cfg() -> ToolConfig {
    ToolConfig {
        issuer: "https://platform.example".into(),
        client_id: "client-1".into(),
        deployment_id: "deployment-1".into(),
        auth_login_url: "https://platform.example/auth".into(),
        auth_token_url: "https://platform.example/token".into(),
        jwks_url: "https://platform.example/jwks".into(),
        tool_url: "https://tool.example".into(),
        private_key_pkcs8: TEST_KEY.to_vec(),
        key_id: "kid-1".into(),
    }
}

fn base_claims() -> Value {
    json!({
        "iss": "https://platform.example",
        "aud": "client-1",
        "sub": "learner-1",
        "exp": 2_000_000_000_i64,
        "iat": 1_999_999_000_i64,
        "nonce": NONCE,
        "https://purl.imsglobal.org/spec/lti/claim/message_type": "LtiResourceLinkRequest",
        "https://purl.imsglobal.org/spec/lti/claim/version": "1.3.0",
        "https://purl.imsglobal.org/spec/lti/claim/deployment_id": "deployment-1",
        "https://purl.imsglobal.org/spec/lti/claim/target_link_uri": "https://tool.example/course/index.html",
        "https://purl.imsglobal.org/spec/lti/claim/resource_link": {"id": "link-1"},
        "https://purl.imsglobal.org/spec/lti/claim/roles": ["http://purl.imsglobal.org/vocab/lis/v2/membership#Learner"],
    })
}

#[test]
fn single_audience_rejects_mismatched_azp() {
    let cfg = cfg();
    let jwks = tool_jwks(&cfg).expect("jwks");
    let header = json!({"alg": "RS256", "typ": "JWT", "kid": "kid-1"});

    for aud in [json!("client-1"), json!(["client-1"])] {
        for bad_azp in [json!("different-client"), json!(null), json!(42)] {
            let mut claims = base_claims();
            claims["aud"] = aud.clone();
            claims["azp"] = bad_azp.clone();
            let token = jwt::sign_rs256(TEST_KEY, &header, &claims).expect("sign");
            let result = validate_message(&cfg, &token, &jwks, NONCE, NOW);
            assert!(
                matches!(result, Err(LtiError::InvalidToken(_))),
                "expected mismatched azp={bad_azp} to be rejected for aud={aud}, got: {result:?}"
            );
        }

        let mut matching = base_claims();
        matching["aud"] = aud.clone();
        matching["azp"] = json!("client-1");
        let token = jwt::sign_rs256(TEST_KEY, &header, &matching).expect("sign");
        assert!(
            validate_message(&cfg, &token, &jwks, NONCE, NOW).is_ok(),
            "expected matching azp to be accepted for aud={aud}"
        );
    }
}

#[test]
fn jwk_selection_requires_rs256_signing_key() {
    let cfg = cfg();
    let base_jwks: Value = serde_json::from_str(&tool_jwks(&cfg).expect("jwks")).expect("json");

    let mut enc_key = base_jwks["keys"][0].clone();
    enc_key["kid"] = json!("enc-key");
    enc_key["use"] = json!("enc");
    enc_key["alg"] = json!("RSA-OAEP");

    let mut sign_only_ops = base_jwks["keys"][0].clone();
    sign_only_ops["kid"] = json!("sign-only-key");
    sign_only_ops["key_ops"] = json!(["sign"]);

    let mut sig_key = base_jwks["keys"][0].clone();
    sig_key["kid"] = json!("sig-key");
    sig_key["use"] = json!("sig");
    sig_key["alg"] = json!("RS256");

    let mixed_jwks = json!({"keys": [sig_key, enc_key, sign_only_ops]}).to_string();

    // Encryption keys and keys without verify key_ops must not verify RS256 signatures.
    for kid in ["enc-key", "sign-only-key"] {
        let header = json!({"alg": "RS256", "typ": "JWT", "kid": kid});
        let token = jwt::sign_rs256(TEST_KEY, &header, &base_claims()).expect("sign");
        let result = validate_message(&cfg, &token, &mixed_jwks, NONCE, NOW);
        assert!(
            matches!(result, Err(LtiError::InvalidToken(_))),
            "expected key {kid} to be refused for RS256 verification, got: {result:?}"
        );
    }

    // A keyless token selects the sole RS256 signing key despite non-signing keys in the JWKS.
    let nokid_header = json!({"alg": "RS256", "typ": "JWT"});
    let nokid_token = jwt::sign_rs256(TEST_KEY, &nokid_header, &base_claims()).expect("sign");
    let result = validate_message(&cfg, &nokid_token, &mixed_jwks, NONCE, NOW);
    assert!(
        result.is_ok(),
        "expected token without kid to match the sole RS256 signing key, got: {result:?}"
    );
}
