//! Port dari 9router `open-sse/config/awsConstants.js`.
//!
//! Hanya konstanta yang dipakai `executors/bedrock.js`, `utils/awsSigv4.js`,
//! `utils/awsEventStream.js`, dan (subset static) `shared/awsCredentials.js`
//! asal. Nilai dan nama field persis asal.
//!
//! ponytail: pola JS `AWS_REGION_PATTERN`/`AWS_PROFILE_PATTERN` dan
//! `BEDROCK.modelFamilyPatterns` disimpan sebagai string sumber regex asal;
//! pencocokan dilakukan tanpa crate `regex` (lihat
//! `shared/awsCredentials.rs::region_is_valid` dan
//! `executors/bedrock.rs::model_family_matches`). Upgrade path: tambahkan
//! crate regex bila pola baru non-trivial muncul.

#![allow(dead_code)]

/// `AWS_SIGV4` (awsConstants.js): konstanta protokol SigV4.
pub struct AwsSigv4Constants {
    pub algorithm: &'static str,
    pub terminator: &'static str,
    pub key_prefix: &'static str,
    pub date_header: &'static str,
    pub security_token_header: &'static str,
}

pub const AWS_SIGV4: AwsSigv4Constants = AwsSigv4Constants {
    algorithm: "AWS4-HMAC-SHA256",
    terminator: "aws4_request",
    key_prefix: "AWS4",
    date_header: "x-amz-date",
    security_token_header: "x-amz-security-token",
};

/// `AWS_CREDENTIAL_MODE` (awsConstants.js).
pub struct AwsCredentialModeConstants {
    pub STATIC: &'static str,
    pub PROFILE: &'static str,
}

pub const AWS_CREDENTIAL_MODE: AwsCredentialModeConstants = AwsCredentialModeConstants {
    STATIC: "static",
    PROFILE: "profile",
};

/// `AWS_CREDENTIAL_REFRESH_LEAD_MS` = 5 * 60 * 1000.
pub const AWS_CREDENTIAL_REFRESH_LEAD_MS: u64 = 5 * 60 * 1000;

/// `AWS_CREDENTIAL_NO_EXPIRY_TTL_MS` = 60 * 1000.
pub const AWS_CREDENTIAL_NO_EXPIRY_TTL_MS: u64 = 60 * 1000;

/// `AWS_REGION_PATTERN` asal: `/^[a-z0-9][a-z0-9-]{0,30}$/`.
pub const AWS_REGION_PATTERN: &str = "^[a-z0-9][a-z0-9-]{0,30}$";

/// `AWS_PROFILE_PATTERN` asal: `/^[\w@+.%: -]{1,64}$/`
/// (`\w` = `[A-Za-z0-9_]` di JS tanpa flag unicode).
pub const AWS_PROFILE_PATTERN: &str = r"^[\w@+.%: -]{1,64}$";

/// `AWS_CREDENTIAL_RESOLVE_TIMEOUT_MS` = 10 * 1000. Hanya dipakai jalur
/// profile SDK asal; jalur Rust static-only tidak memakainya.
pub const AWS_CREDENTIAL_RESOLVE_TIMEOUT_MS: u64 = 10 * 1000;

/// `AWS_CREDENTIAL_PROVIDERS_MODULE` (hanya untuk teks pesan error asal).
pub const AWS_CREDENTIAL_PROVIDERS_MODULE: &str = "@aws-sdk/credential-providers";

/// `AWS_EVENTSTREAM` (awsConstants.js): batas framing bersama semua consumer.
pub struct AwsEventStreamConstants {
    pub max_message_bytes: usize,
    pub max_headers_bytes: usize,
}

pub const AWS_EVENTSTREAM: AwsEventStreamConstants = AwsEventStreamConstants {
    max_message_bytes: 24 * 1024 * 1024,
    max_headers_bytes: 128 * 1024,
};

/// `BEDROCK` (awsConstants.js). `model_family_patterns`/`model_family_hints`
/// dipetakan dari wire format ke pola/hint asal
/// (`modelFamilyPatterns`/`modelFamilyHints`).
pub struct BedrockConstants {
    pub service: &'static str,
    pub default_region: &'static str,
    pub anthropic_version: &'static str,
    pub stream_path: &'static str,
    pub invoke_path: &'static str,
    pub chunk_event_name: &'static str,
    pub model_family_patterns: &'static [(&'static str, &'static str)],
    pub model_family_hints: &'static [(&'static str, &'static str)],
    pub terminal_event_type: &'static str,
    pub probe_path: &'static str,
    pub probe_timeout_ms: u64,
    pub error_type_header: &'static str,
    pub access_denied_error_type: &'static str,
}

impl BedrockConstants {
    /// `BEDROCK.modelFamilyPatterns[wireFormat]`.
    pub fn model_family_pattern(&self, wire_format: &str) -> Option<&'static str> {
        self.model_family_patterns
            .iter()
            .find(|(k, _)| *k == wire_format)
            .map(|(_, v)| *v)
    }

    /// `BEDROCK.modelFamilyHints[wireFormat]`.
    pub fn model_family_hint(&self, wire_format: &str) -> Option<&'static str> {
        self.model_family_hints
            .iter()
            .find(|(k, _)| *k == wire_format)
            .map(|(_, v)| *v)
    }
}

pub const BEDROCK: BedrockConstants = BedrockConstants {
    service: "bedrock",
    default_region: "us-east-1",
    anthropic_version: "bedrock-2023-05-31",
    stream_path: "invoke-with-response-stream",
    invoke_path: "invoke",
    chunk_event_name: "chunk",
    model_family_patterns: &[
        ("claude", r"(^|[./])anthropic\."),
        ("openai", r"(^|[./])xai\."),
    ],
    model_family_hints: &[
        (
            "claude",
            "an Anthropic model, e.g. \"us.anthropic.claude-sonnet-4-5-20250929-v1:0\"",
        ),
        ("openai", "an xAI model, e.g. \"us.xai.grok-4.6\""),
    ],
    terminal_event_type: "message_stop",
    probe_path: "foundation-models",
    probe_timeout_ms: 8000,
    error_type_header: "x-amzn-errortype",
    access_denied_error_type: "AccessDeniedException",
};

pub fn module_name() -> &'static str {
    "open-sse/config/awsConstants.js"
}
