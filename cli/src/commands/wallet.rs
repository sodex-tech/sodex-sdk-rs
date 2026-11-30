use alloy::signers::local::PrivateKeySigner;
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use sodex_sdk::{Error, ErrorKind, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

#[derive(Subcommand)]
pub enum Wallet {
    /// Create an encrypted local wallet.
    Create(Destination),
    /// Import a private key entered through a hidden prompt.
    Import(Destination),
    /// List keystores in ~/.foundry/keystores unless a directory is supplied.
    List { directory: Option<PathBuf> },
    /// Decrypt a keystore locally and display its signing address.
    Address {
        /// Foundry keystore name or file path.
        keystore: PathBuf,
    },
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct Destination {
    /// Write to an explicit file path.
    path: Option<PathBuf>,
    /// Write this Foundry keystore name under ~/.foundry/keystores.
    #[arg(long, value_name = "NAME")]
    name: Option<PathBuf>,
}

pub fn run(command: Wallet) -> Result<Value> {
    match command {
        Wallet::Create(destination) => store(destination, PrivateKeySigner::random()),
        Wallet::Import(destination) => {
            let input = prompt("Private key: ")?;
            let signer = input
                .trim()
                .parse()
                .map_err(|_| invalid("invalid private key"))?;
            store(destination, signer)
        }
        Wallet::List { directory } => {
            let use_default = directory.is_none();
            let directory = match directory {
                Some(directory) => directory,
                None => foundry_keystores()?,
            };
            let entries = match fs::read_dir(directory) {
                Ok(entries) => entries,
                Err(error) if use_default && error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(json!([]));
                }
                Err(error) => return Err(configuration(error)),
            };
            let mut wallets = Vec::new();
            for entry in entries {
                let entry = entry.map_err(configuration)?;
                if entry.file_type().map_err(configuration)?.is_file() {
                    wallets.push(entry.path());
                }
            }
            wallets.sort();
            Ok(json!(wallets))
        }
        Wallet::Address { keystore } => Ok(json!({"address":load(&keystore)?.address()})),
    }
}

pub fn load(reference: &Path) -> Result<PrivateKeySigner> {
    let mut path = reference.to_path_buf();
    if is_name(reference)
        && let Ok(dir) = foundry_keystores()
    {
        let named_path = dir.join(reference);
        match named_path.symlink_metadata() {
            Ok(_) => path = named_path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(configuration(error)),
        }
    }
    if !path.is_file() {
        return Err(Error::new(
            ErrorKind::MissingConfiguration,
            "keystore not found in ~/.foundry/keystores or at the supplied path",
        ));
    }
    let password = prompt("Keystore password: ")?;
    PrivateKeySigner::decrypt_keystore(path, password.as_bytes())
        .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot decrypt keystore"))
}

fn is_name(reference: &Path) -> bool {
    reference.file_name() == Some(reference.as_os_str())
}

fn foundry_keystores() -> Result<PathBuf> {
    std::env::home_dir()
        .filter(|home| !home.as_os_str().is_empty())
        .map(|home| home.join(".foundry").join("keystores"))
        .ok_or_else(|| {
            Error::new(
                ErrorKind::MissingConfiguration,
                "home directory is unavailable",
            )
        })
}

fn store(destination: Destination, signer: PrivateKeySigner) -> Result<Value> {
    let (path, create_directory) = match destination.name {
        Some(name) => {
            if !is_name(&name) {
                return Err(invalid("keystore name must be a single filename"));
            }
            (foundry_keystores()?.join(name), true)
        }
        None => (
            destination.path.expect("clap requires a destination"),
            false,
        ),
    };
    if path.exists() {
        return Err(invalid("keystore already exists"));
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let password = prompt("New keystore password: ")?;
    if password.is_empty() {
        return Err(invalid("keystore password cannot be empty"));
    }
    let confirmation = prompt("Repeat password: ")?;
    if *password != *confirmation {
        return Err(invalid("passwords do not match"));
    }
    if create_directory {
        fs::create_dir_all(parent).map_err(configuration)?;
    }

    let private = Zeroizing::new(signer.to_bytes().0);
    let temp = tempfile::tempdir_in(parent).map_err(configuration)?;
    PrivateKeySigner::encrypt_keystore(
        temp.path(),
        &mut rand::rngs::OsRng,
        private.as_slice(),
        password.as_bytes(),
        Some("wallet"),
    )
    .map_err(|_| Error::new(ErrorKind::SigningFailed, "cannot encrypt keystore"))?;

    let content = fs::read(temp.path().join("wallet")).map_err(configuration)?;
    write_private(&path, &content)?;
    Ok(json!({"address":signer.address(), "keystore":path}))
}

pub(crate) fn write_private(path: &Path, content: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(configuration)?;
    temporary.write_all(content).map_err(configuration)?;
    temporary.as_file().sync_all().map_err(configuration)?;
    temporary
        .persist_noclobber(path)
        .map_err(|failure| configuration(failure.error))?;
    Ok(())
}

fn prompt(text: &str) -> Result<Zeroizing<String>> {
    rpassword::prompt_password(text)
        .map(Zeroizing::new)
        .map_err(configuration)
}

fn configuration(error: std::io::Error) -> Error {
    Error::new(
        ErrorKind::MissingConfiguration,
        format!("local keystore I/O failed: {error}"),
    )
}

fn invalid(message: &str) -> Error {
    Error::new(ErrorKind::InvalidInput, message)
}
