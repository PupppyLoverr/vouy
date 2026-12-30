pub(super) const NO_MODELS: &str = "Muse returned no models; run `muse` and sign in with /login";

pub(super) fn says_signed_out(message: &str) -> bool {
    let message = message.trim_start().to_ascii_lowercase();
    message.starts_with("not logged in") || message.starts_with("missing meta credentials")
}
