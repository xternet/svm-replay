use super::super::{array, Value};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::collections::{BTreeMap, BTreeSet};

pub(in super::super) struct Instruction<'a> {
    pub program: &'a str,
    pub path: Vec<usize>,
    pub accounts: Vec<usize>,
    pub data: Vec<u8>,
}

fn index(value: &Value) -> Option<usize> {
    usize::try_from(value.as_u64()?).ok()
}

fn instruction<'a>(
    row: &Value,
    path: Vec<usize>,
    keys: &[&'a str],
    inner: bool,
) -> Option<Instruction<'a>> {
    let accounts = array(row, "accounts")
        .ok()?
        .iter()
        .map(index)
        .collect::<Option<Vec<_>>>()?;
    if accounts.iter().any(|&i| i >= keys.len()) {
        return None;
    }
    let program = keys.get(index(&row["programIdIndex"])?)?;
    let data = if inner {
        STANDARD.decode(row["dataBase64"].as_str()?).ok()?
    } else {
        bs58::decode(row["data"].as_str()?).into_vec().ok()?
    };
    Some(Instruction {
        program,
        path,
        accounts,
        data,
    })
}

fn with_inner<'a>(
    outer: &[&Value],
    original: &Value,
    keys: &[&'a str],
) -> Option<Vec<Instruction<'a>>> {
    let trace = &original["instructionTrace"];
    if trace["schema"] != "svm-inner-instructions/v1" {
        return None;
    }
    let mut groups = BTreeMap::new();
    for group in array(trace, "groups").ok()? {
        let i = index(&group["index"])?;
        if i >= outer.len()
            || groups
                .insert(i, array(group, "instructions").ok()?)
                .is_some()
        {
            return None;
        }
    }
    let mut result = Vec::new();
    let mut paths = BTreeSet::new();
    for (i, row) in outer.iter().enumerate() {
        result.push(instruction(row, vec![i], keys, false)?);
        if let Some(inner) = groups.get(&i) {
            for row in *inner {
                let path = array(row, "path")
                    .ok()?
                    .iter()
                    .map(index)
                    .collect::<Option<Vec<_>>>()?;
                if path.len() < 2
                    || path.first() != Some(&i)
                    || index(&row["stackHeight"]) != Some(path.len())
                    || !paths.insert(path.clone())
                {
                    return None;
                }
                result.push(instruction(row, path, keys, true)?);
            }
        }
    }
    Some(result)
}

fn committed(rows: &[Instruction<'_>], original: &Value) -> Option<BTreeSet<usize>> {
    let mut stack: Vec<usize> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    let mut succeeded: Vec<bool> = Vec::new();
    for log in array(original, "logs").ok()? {
        let Some((program, event)) = log
            .as_str()?
            .strip_prefix("Program ")
            .and_then(|line| line.split_once(' '))
        else {
            continue;
        };
        // User/program text uses "Program log:" or "Program data:", not a program ID.
        if program.ends_with(':') {
            continue;
        }
        if let Some(depth) = event
            .strip_prefix("invoke [")
            .and_then(|event| event.strip_suffix(']'))
        {
            let i = parents.len();
            let row = rows.get(i)?;
            let parent = stack.last().copied();
            if depth.parse::<usize>().ok()? != stack.len() + 1
                || row.path.len() != stack.len() + 1
                || row.program != program
                || parent.is_some_and(|parent| rows[parent].path != row.path[..row.path.len() - 1])
            {
                return None;
            }
            parents.push(parent);
            succeeded.push(false);
            stack.push(i);
        } else if event == "success" || event.starts_with("failed: ") {
            let i = stack.pop()?;
            if rows[i].program != program {
                return None;
            }
            succeeded[i] = event == "success";
        }
    }
    if !stack.is_empty() || parents.len() != rows.len() {
        return None;
    }
    for (i, parent) in parents.into_iter().enumerate() {
        if let Some(parent) = parent {
            succeeded[i] = succeeded[i] && succeeded[parent];
        }
    }
    Some(
        succeeded
            .into_iter()
            .enumerate()
            .filter_map(|(i, ok)| ok.then_some(i))
            .collect(),
    )
}

pub(in super::super) fn settled<'a>(
    message: &Value,
    original: &Value,
    keys: &[&'a str],
) -> (Vec<Instruction<'a>>, &'static str) {
    let Ok(outer) = array(message, "instructions") else {
        return (Vec::new(), "UNAVAILABLE");
    };
    let outer: Vec<_> = outer.iter().collect();
    if let Some(rows) = with_inner(&outer, original, keys) {
        if let Some(committed) = committed(&rows, original) {
            return (
                rows.into_iter()
                    .enumerate()
                    .filter_map(|(i, row)| committed.contains(&i).then_some(row))
                    .collect(),
                "MATCHED",
            );
        }
    }
    // A successful original proves its top-level instructions committed, even when a
    // runtime does not print every precompile or CPI frame.
    (
        outer
            .into_iter()
            .enumerate()
            .filter_map(|(i, row)| instruction(row, vec![i], keys, false))
            .collect(),
        "UNAVAILABLE",
    )
}
