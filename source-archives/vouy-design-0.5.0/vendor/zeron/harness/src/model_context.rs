use crate::{HarnessError, ModelContext};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use zeron_proto::HarnessId;

pub(crate) fn root(variable: &str, fallback: PathBuf) -> PathBuf {
    std::env::var_os(variable)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or(fallback)
}

/// What a list of models belongs to: the program and its version. Unlike upstream this reads no
/// sign-in, settings or key files of the agent.
pub(crate) fn context(id: HarnessId, binary: &Path) -> Result<ModelContext, HarnessError> {
    let binary = binary
        .canonicalize()
        .unwrap_or_else(|_| binary.to_path_buf());
    let version = crate::executable::binary_version(&binary).map(|v| v.to_string());
    let mut hash = Sha256::new();
    field(&mut hash, binary.as_os_str().as_encoded_bytes());
    field(&mut hash, version.as_deref().unwrap_or("unknown").as_bytes());
    if let Ok(metadata) = binary.metadata() {
        let stamp = format!("{:?}:{}", metadata.modified().ok(), metadata.len());
        field(&mut hash, stamp.as_bytes());
    }
    crate::catalog_env::hash_into(&mut hash, id);
    Ok(ModelContext {
        hash: format!("{:x}", hash.finalize()),
        sample_fingerprint: None,
        binary_path: binary,
        binary_version: version,
        cacheable: true,
    })
}

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

impl ModelContext {
    pub(crate) fn key(&self) -> [u8; 32] {
        Sha256::digest(self.hash.as_bytes()).into()
    }
    pub(crate) fn log(&self) {
        tracing::info!(binary_path = %self.binary_path.display(), binary_version = self.binary_version.as_deref().unwrap_or("unknown"), "Model discovery binary");
    }
}
