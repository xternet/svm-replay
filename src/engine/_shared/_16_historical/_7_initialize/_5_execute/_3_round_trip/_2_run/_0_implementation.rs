use super::*;

pub(in super::super::super) fn run(
    session: &mut VerifiedSession,
    request: &OrcaRoundTrip,
    budget: &ExecutionBudget,
) -> Result<(Vec<Value>, Value), Error> {
    let plan = request.plan()?;
    if session.pins()["executionBlockhash"] != plan.blockhash() {
        return Err(invalid(
            "both round-trip packets must use the exact slot's parent blockhash",
        ));
    }
    let read = |session: &mut VerifiedSession, key: &str| -> Result<Value, Error> {
        let result = session.request(
            SessionCommand::Accounts {
                pubkeys: vec![key.to_owned()],
            },
            budget,
        )?;
        let Some([account]) = result.as_array().map(Vec::as_slice) else {
            return Err(invalid("native round-trip account observation missing"));
        };
        Ok(account.clone())
    };
    assert_pool(&read(session, &request.pool)?, request, &plan)?;
    let (input_account, output_account) = plan.token_accounts();
    let balances = |session: &mut VerifiedSession| -> Result<[u64; 2], Error> {
        Ok([
            token_amount(
                &read(session, input_account)?,
                input_account,
                &request.input_mint,
                plan.payer(),
            )?,
            token_amount(
                &read(session, output_account)?,
                output_account,
                &request.output_mint,
                plan.payer(),
            )?,
        ])
    };
    let before = balances(session)?;
    let buy = send(session, &request.buy_transaction_base64, budget)?;
    let mut report = json!({"schema":"svm-orca-classic-round-trip/v1","pool":request.pool,"payer":plan.payer(),
        "inputMint":request.input_mint,"outputMint":request.output_mint,"inputAccount":input_account,"outputAccount":output_account,
        "before":atoms(before),"buySha256":Digest::of(history::data(&request.buy_transaction_base64)?) });
    if buy["status"] != "ok" {
        report["status"] = json!("BUY_FAILED");
        return Ok((vec![buy], report));
    }
    let after_buy = balances(session).map_err(|error| after_buy_error(error, &buy))?;
    report["afterBuy"] = atoms(after_buy);
    report["buySpentAtoms"] = json!(before[0]
        .checked_sub(after_buy[0])
        .map(|amount| amount.to_string()));
    let Some(credit) = buy_credit(before[1], after_buy[1]) else {
        report["status"] = json!("NO_BUY_CREDIT");
        return Ok((vec![buy], report));
    };
    let sell_wire = plan.sell_wire(credit)?;
    report["creditedAtoms"] = json!(credit.to_string());
    report["sellRequestedAtoms"] = json!(credit.to_string());
    report["sellSha256"] = json!(Digest::of(history::data(&sell_wire)?));
    let sell = send(session, &sell_wire, budget).map_err(|error| after_buy_error(error, &buy))?;
    if sell["status"] != "ok" {
        report["status"] = json!("SELL_FAILED");
        return Ok((vec![buy, sell], report));
    }
    let after_sell = balances(session).map_err(|error| {
        let code = error.code.clone();
        Error::new(
            code,
            "native sell returned but its token deltas could not be proven",
        )
        .with_details(json!({"cause":error,"buy":buy,"sell":sell}))
    })?;
    report["afterSell"] = atoms(after_sell);
    let debit = after_buy[1].checked_sub(after_sell[1]);
    report["soldAtoms"] = json!(debit.map(|amount| amount.to_string()));
    let proceeds = buy_credit(after_buy[0], after_sell[0]);
    report["sellCreditedAtoms"] = json!(proceeds.map(|amount| amount.to_string()));
    report["status"] = json!(if debit != Some(credit) {
        "SELL_AMOUNT_MISMATCH"
    } else if proceeds.is_none() {
        "NO_SELL_CREDIT"
    } else {
        "COMPLETED"
    });
    Ok((vec![buy, sell], report))
}

fn atoms([input, output]: [u64; 2]) -> Value {
    json!({"inputAtoms":input.to_string(),"outputAtoms":output.to_string()})
}

fn after_buy_error(error: Error, buy: &Value) -> Error {
    Error::new(
        error.code.clone(),
        "native buy ran but the round trip is not verifiable",
    )
    .with_details(json!({"cause":error,"buy":buy}))
}

pub(in super::super::super) fn send(
    session: &mut VerifiedSession,
    wire: &str,
    budget: &ExecutionBudget,
) -> Result<Value, Error> {
    let result = session.request(
        SessionCommand::Send {
            transaction_base64: wire.to_owned(),
            sig_verify: false,
        },
        budget,
    )?;
    if !result["status"].is_string() || !result["logs"].is_array() {
        return Err(invalid("native payload execution output malformed").with_details(result));
    }
    Ok(result)
}
