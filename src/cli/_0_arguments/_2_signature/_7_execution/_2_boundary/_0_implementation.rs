use super::*;

pub(in super::super) enum Selector {
    After(After),
    SlotStart(u64),
}

impl Selector {
    pub(in super::super) fn parse(options: &Options) -> Result<Self, Error> {
        if let Some(slot) = &options.slot_start {
            if slot.bytes().all(|byte| byte.is_ascii_digit()) {
                if let Ok(After::Slot(number @ 1..)) = slot.parse::<After>() {
                    return Ok(Self::SlotStart(number));
                }
            }
            return Err(Error::new(
                "INVALID_SELECTOR",
                "--slot-start requires a positive decimal slot",
            ));
        }
        let selector = options
            .after
            .as_deref()
            .map(str::parse::<After>)
            .transpose()?
            .or_else(|| options.tx.clone().map(After::Transaction))
            .ok_or_else(|| {
                Error::new(
                    "INVALID_REQUEST",
                    "--tx, --after or --slot-start is required",
                )
            })?;
        if let After::Transaction(signature) = &selector {
            svm_replay_engine::shared::history::address(signature, 64)?;
        }
        Ok(Self::After(selector))
    }

    pub(in super::super) fn is_exact(&self) -> bool {
        matches!(self, Self::SlotStart(_))
    }

    pub(in super::super) fn initializes(&self) -> bool {
        !matches!(self, Self::After(After::Transaction(_)))
    }

    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn prepare(
        self,
        options: &Options,
        provider: &AlchemySource,
        catalog: &InstalledCatalog,
        limits: Limits,
        registry: &Registry,
        replacement: Option<String>,
        overrides: Option<Value>,
        tracing: bool,
    ) -> Result<Boundary, Error> {
        if self.initializes()
            && (tracing
                || !options.controls.bank_input.is_empty()
                || replacement.is_some()
                || overrides.is_some())
        {
            return Err(Error::new("UNSUPPORTED_INITIALIZED_OPTION",
                "slot initialization does not yet accept tracing, external Bank inputs or legacy replacements"));
        }
        match self {
            Self::After(After::Transaction(signature)) => {
                Ok(Boundary::Transaction(prepare_with_registry(
                    &signature,
                    provider,
                    catalog,
                    replacement,
                    overrides,
                    limits,
                    registry,
                )?))
            }
            Self::After(After::Slot(after)) => Ok(Boundary::Initialization(
                prepare_initialization_with_registry(after, provider, catalog, limits, registry)?,
            )),
            Self::SlotStart(slot) => Ok(Boundary::Initialization(
                prepare_slot_start_with_registry(slot, provider, catalog, limits, registry)?,
            )),
        }
    }
}
