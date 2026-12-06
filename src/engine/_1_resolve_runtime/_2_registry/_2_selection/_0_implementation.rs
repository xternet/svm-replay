use super::*;
use std::cmp::Reverse;
use std::collections::BTreeMap;

impl Registry {
    /// Prefer the pinned reviewed binding. Otherwise choose the nearest installed pinned
    /// profile with all capabilities known to be required. Selection alone is not verification.
    pub fn select_installed(
        &self,
        slot: u64,
        genesis: &str,
        workers: &[WorkerDescriptor],
        required: &[&str],
    ) -> Result<(String, Value), Error> {
        let reviewed = self
            .profiles
            .iter()
            .find(|profile| (profile.earliest_slot..=profile.latest_slot).contains(&slot));
        let mut candidates = Vec::new();
        let mut has_pinned_worker = false;
        for worker in workers {
            let Some(source) = self
                .executors
                .iter()
                .find(|source| source["id"] == worker.executor_source_id)
            else {
                continue;
            };
            has_pinned_worker = true;
            if source["packageName"] != worker.family
                || source["reviewedSourceSha256"] != json!(worker.source_sha256)
            {
                return Err(Error::new(
                    "WORKER_IDENTITY",
                    format!("{} differs from the pinned executor", worker.family),
                ));
            }
            if !["guarded-generic-sysvars/v1"]
                .into_iter()
                .chain(required.iter().copied())
                .all(|capability| worker.capabilities.iter().any(|value| value == capability))
            {
                continue;
            }
            for profile in self
                .profiles
                .iter()
                .filter(|profile| profile.executor_source_id == worker.executor_source_id)
            {
                if (profile.earliest_slot..=profile.latest_slot).contains(&slot) {
                    return Ok((worker.family.clone(), self.bind(slot, worker)?));
                }
                let distance =
                    slot.abs_diff(slot.clamp(profile.earliest_slot, profile.latest_slot));
                candidates.push((
                    distance,
                    Reverse(profile.latest_slot),
                    worker,
                    profile.profile_id.clone(),
                    profile.earliest_slot,
                ));
            }
            if let Some(observation) = source.get("observedAtSlot") {
                let anchor = observation
                    .as_u64()
                    .filter(|v| *v <= 9_007_199_254_740_991)
                    .ok_or_else(|| {
                        Error::new(
                            "RUNTIME_REGISTRY",
                            "invalid unreviewed runtime observation slot",
                        )
                    })?;
                let profile = Digest::of(format!(
                    "svm-unreviewed-runtime/v1\n{}\n{}\n{anchor}\n",
                    worker.executor_source_id,
                    worker.source_sha256.as_str()
                ));
                candidates.push((
                    slot.abs_diff(anchor),
                    Reverse(anchor),
                    worker,
                    profile,
                    anchor,
                ));
            }
        }
        let Some((_, Reverse(anchor_end), worker, profile_id, anchor_start)) = candidates
            .into_iter()
            .min_by(|a, b| (a.0, a.1, a.2.family.as_str()).cmp(&(b.0, b.1, b.2.family.as_str())))
        else {
            let code = if has_pinned_worker {
                "UNSUPPORTED_RUNTIME_CAPABILITY"
            } else {
                "UNSUPPORTED_RUNTIME"
            };
            return Err(Error::new(
                code,
                format!("no installed pinned runtime can attempt slot {slot}"),
            )
            .with_details(
                json!({"requiredCapabilities":required,"missingInputs":["PINNED_CAPABLE_WORKER"]}),
            ));
        };
        let reason = match reviewed {
            None => "NO_REVIEWED_PROFILE",
            Some(profile)
                if workers
                    .iter()
                    .any(|worker| worker.executor_source_id == profile.executor_source_id) =>
            {
                "REVIEWED_WORKER_LACKS_CAPABILITY"
            }
            Some(_) => "REVIEWED_WORKER_NOT_INSTALLED",
        };
        let runtime = self.executor(&worker.executor_source_id)?["solanaProgramRuntimeVersion"]
            .as_str()
            .ok_or_else(|| Error::new("RUNTIME_REGISTRY", "runtime release version missing"))?;
        let (additions, mut selection) = self.feature_evidence(slot, genesis, worker)?;
        let object = selection
            .as_object_mut()
            .ok_or_else(|| Error::new("RUNTIME_REGISTRY", "invalid selection"))?;
        object.extend([
            ("status".into(),json!("UNREVIEWED_RUNTIME")),
            ("review".into(),json!("UNREVIEWED")),
            ("label".into(),json!("Unreviewed runtime")),
            ("warning".into(),json!(format!("Unreviewed runtime: trying Agave {runtime} at slot {slot}. Original verification is separate."))),
            ("policy".into(),json!("nearest-pinned-capable-runtime")),
            ("reason".into(),json!(reason)),
            ("targetSlot".into(),json!(slot)),
            ("anchorSlots".into(),json!([anchor_start,anchor_end])),
            ("reviewedThroughSlot".into(),json!(self.window.latest_slot)),
        ]);
        let binding = self.bind_selected(
            slot,
            &profile_id,
            &worker.executor_source_id,
            worker,
            Some(selection),
            &additions,
        )?;
        Ok((worker.family.clone(), binding))
    }

    fn feature_evidence(
        &self,
        slot: u64,
        genesis: &str,
        worker: &WorkerDescriptor,
    ) -> Result<(BTreeMap<String, u64>, Value), Error> {
        let source = match &self.feature_observation {
            Some(feature) => feature.active_at(genesis, slot)?,
            None => None,
        };
        let dictionary = self.dictionaries.get(&worker.executor_source_id);
        let mut missing = Vec::new();
        if source.is_none() {
            missing.push("FINALIZED_FEATURE_OBSERVATION");
        }
        if dictionary.is_none() {
            missing.push("WORKER_FEATURE_DICTIONARY");
        }
        let mut additions = BTreeMap::new();
        let mut uncatalogued = Vec::new();
        let mut observed = Vec::new();
        let mut context_slot = None;
        if let Some((context, active)) = source {
            context_slot = Some(context);
            let known: BTreeMap<_, _> = self
                .features
                .iter()
                .map(|row| {
                    let id = row["id"].as_str().ok_or_else(|| {
                        Error::new("RUNTIME_REGISTRY", "reviewed feature ID missing")
                    })?;
                    let activation = match row.get("activationSlot") {
                        Some(Value::Null) => None,
                        Some(value) => Some(value.as_u64().ok_or_else(|| {
                            Error::new("RUNTIME_REGISTRY", "invalid reviewed feature activation")
                        })?),
                        None => {
                            return Err(Error::new(
                                "RUNTIME_REGISTRY",
                                "reviewed feature activation missing",
                            ))
                        }
                    };
                    Ok((id, activation))
                })
                .collect::<Result<_, Error>>()?;
            for (id, activation) in active {
                if known
                    .get(id.as_str())
                    .is_some_and(|expected| expected.is_some_and(|expected| expected != activation))
                {
                    return Err(Error::new(
                        "RUNTIME_FEATURE_INTEGRITY",
                        format!("conflicting activation for {id}"),
                    ));
                }
                observed.push(id.clone());
                match dictionary {
                    Some(dictionary) if !dictionary.contains(&id) => uncatalogued.push(id),
                    Some(_) if known.get(id.as_str()).is_none_or(Option::is_none) => {
                        additions.insert(id, activation);
                    }
                    _ => {}
                }
            }
        }
        Ok((
            additions,
            json!({"featureObservationContextSlot":context_slot,
            "featureObservationSha256":self.feature_observation.as_ref().map(|observation|observation.sha256()),
            "observedActiveFeatureIds":observed,"uncataloguedActiveFeatureIds":uncatalogued,
            "uncataloguedDoesNotImplyUnsupported":true,"missingInputs":missing}),
        ))
    }
}
