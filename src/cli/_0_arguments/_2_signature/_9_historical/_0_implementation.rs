use super::*;
use crate::arguments::help;
use svm_replay_engine::shared::historical::{ProviderOptions, ResolvedProvider};

pub(in super::super) enum Selection {
    TxLab,
    LegacyAlchemy,
    ConfiguredAlchemy(ResolvedProvider),
}

#[derive(Args, Default)]
#[group(id = "HistoricalProviderOptions")]
pub(crate) struct Options {
    /// Historical provider name (txlab or alchemy), not an API key.
    #[arg(long = "provider", alias = "historical-provider", value_name = "NAME", help_heading = help::PROVIDER, requires = "replay_target", conflicts_with = "alchemy_config")]
    historical_provider: Option<String>,
    /// Use the configured Alchemy key instead of keyless TxLab.
    #[arg(long, help_heading = help::PROVIDER, requires = "replay_target",
        conflicts_with_all = ["historical_provider", "historical_config", "historical_key", "historical_key_file", "alchemy_config"])]
    alchemy: bool,
    /// Optional provider TOML; defaults to ./svm-replay.toml when present.
    #[arg(long = "config", alias = "historical-config", value_name = "FILE", help_heading = help::PROVIDER, requires = "replay_target", conflicts_with = "alchemy_config")]
    historical_config: Option<PathBuf>,
    /// API key or env:VARIABLE; prefer env/file to avoid shell history exposure.
    #[arg(long = "key", alias = "historical-key", value_name = "KEY|env:NAME", help_heading = help::PROVIDER, requires = "replay_target", conflicts_with_all = ["historical_key_file", "alchemy_config"])]
    historical_key: Option<String>,
    /// Read the provider credential from FILE without storing it in results.
    #[arg(long = "key-file", alias = "historical-key-file", value_name = "FILE", help_heading = help::PROVIDER, requires = "replay_target", conflicts_with = "alchemy_config")]
    historical_key_file: Option<PathBuf>,
}

impl Options {
    pub(in super::super) fn resolve(
        &self,
        legacy_file: Option<&std::path::Path>,
        legacy_configured: bool,
    ) -> Result<Selection, Error> {
        if self.historical_provider.as_deref() == Some("txlab") {
            if legacy_file.is_some()
                || self.historical_key.is_some()
                || self.historical_key_file.is_some()
                || self.historical_config.is_some()
            {
                return Err(Error::new(
                    "SOURCE_CONFIGURATION",
                    "the fixed TxLab provider is keyless and does not accept key or config options",
                ));
            }
            return Ok(Selection::TxLab);
        }
        if legacy_configured || self.alchemy {
            credentials::load(legacy_file)?;
            return Ok(Selection::LegacyAlchemy);
        }
        let options = ProviderOptions {
            config: self.historical_config.clone(),
            provider: self.historical_provider.clone(),
            key: self.historical_key.clone(),
            key_file: self.historical_key_file.clone(),
        };
        let project = match std::fs::symlink_metadata("svm-replay.toml") {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => {
                return Err(Error::new(
                    "SOURCE_CONFIGURATION",
                    "cannot inspect svm-replay.toml",
                ))
            }
        };
        if options.is_explicit() || project {
            if legacy_file.is_some() {
                return Err(Error::new(
                    "SOURCE_CONFIGURATION",
                    "use --historical-key-file with historical provider configuration",
                ));
            }
            options.resolve().map(Selection::ConfiguredAlchemy)
        } else if legacy_file.is_some() {
            credentials::load(legacy_file)?;
            Ok(Selection::LegacyAlchemy)
        } else {
            credentials::load_dotenv()?;
            Ok(match std::env::var_os("API_ALCHEMY") {
                Some(_) => Selection::LegacyAlchemy,
                None => Selection::TxLab,
            })
        }
    }
}
