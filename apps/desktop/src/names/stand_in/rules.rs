//! The door's rules over a [`NamesTable`] (docs/specs/names.md, The door),
//! as `mdoc_vault`'s, which it keeps to itself: pure functions of the
//! table. A refused action returns before it changes anything. They go
//! with the stand-in when #1597 gives each Project its table in the Vault.
use mdoc_pii::{
    Category,
    names::{NameError, NameId, NameRef, NameStep, NameStepKind, Named, WordingNo, valid_alias},
    new_key,
    restore::parse_alias,
};
use mdoc_vault::{NamesTable, names::Name};

/// The revision the action being applied writes.
fn next(table: &NamesTable) -> u64 {
    table.revision + 1
}

fn index(table: &NamesTable, id: &str) -> Result<usize, NameError> {
    (table.names.iter().position(|name| name.id == id))
        .ok_or_else(|| NameError::Unknown(id.to_string()))
}

/// The index of `id`, refused when unknown or forgotten.
fn live(table: &NamesTable, id: &str) -> Result<usize, NameError> {
    let at = index(table, id)?;
    if table.names[at].forgotten() {
        return Err(NameError::Forgotten(id.to_string()));
    }
    Ok(at)
}

/// Whether `id`'s links pass through `through`, itself included.
fn passes_through(table: &NamesTable, id: &str, through: &str) -> bool {
    let mut at = Some(id);
    for _ in 0..=table.names.len() {
        match at {
            Some(current) if current == through => return true,
            Some(current) => at = table.name(current).and_then(|n| n.merged_into.as_deref()),
            None => return false,
        }
    }
    false
}

/// Every name whose links pass through `through`, in creation order.
fn reached(table: &NamesTable, through: &str) -> Vec<usize> {
    (0..table.names.len())
        .filter(|&at| passes_through(table, &table.names[at].id, through))
        .collect()
}

/// A new generated alias of `category`, and `given` raised to it.
fn give_alias(table: &mut NamesTable, category: Category) -> Result<String, NameError> {
    let alias = (table.next_alias(category)).ok_or(NameError::NoAlias(category))?;
    note_alias(table, &alias);
    Ok(alias)
}

/// `given` rises with every alias of the generated shape a name takes.
pub(super) fn note_alias(table: &mut NamesTable, alias: &str) {
    let Some((category, number)) = parse_alias(alias) else {
        return;
    };
    match table.given.iter_mut().find(|(c, _)| *c == category) {
        Some((_, given)) => *given = (*given).max(number),
        None => table.given.push((category, number)),
    }
}

fn push_name(
    table: &mut NamesTable,
    category: Category,
    wordings: Vec<Option<String>>,
    alias: Option<String>,
) -> Result<usize, NameError> {
    let (alias, custom) = match alias {
        Some(alias) => {
            note_alias(table, &alias);
            (alias, true)
        }
        None => (give_alias(table, category)?, false),
    };
    let changed = next(table);
    table.names.push(Name {
        id: new_key(),
        alias,
        custom,
        earlier: Vec::new(),
        category,
        wordings,
        merged_into: None,
        changed,
    });
    Ok(table.names.len() - 1)
}

/// `name_wordings`: one answer per ask, each seeing the names the asks
/// before it made.
pub(super) fn name_wordings(
    table: &mut NamesTable,
    asked: &[(Category, &str)],
) -> Result<Vec<Named>, NameError> {
    let mut answers = Vec::with_capacity(asked.len());
    for &(category, wording) in asked {
        let holders: Vec<(usize, WordingNo)> = (table.names.iter().enumerate())
            .filter(|(_, name)| name.category == category && !name.forgotten())
            .filter_map(|(at, name)| name.number_of(wording).map(|number| (at, number)))
            .collect();
        if holders.is_empty() {
            let at = push_name(table, category, vec![Some(wording.to_string())], None)?;
            answers.push(Named::One(NameRef {
                name: table.names[at].id.clone(),
                wording: 0,
            }));
            continue;
        }
        let mut shown: Vec<NameId> = Vec::new();
        for &(at, _) in &holders {
            let root = table.shown_id(&table.names[at].id).unwrap_or_default();
            if !shown.iter().any(|id| *id == root) {
                shown.push(root.to_string());
            }
        }
        if let [root] = shown.as_slice() {
            // The group's root when it holds the wording, else its earliest
            // holder.
            let (at, number) = (holders.iter())
                .find(|(at, _)| table.names[*at].id == *root)
                .unwrap_or(&holders[0]);
            answers.push(Named::One(NameRef {
                name: table.names[*at].id.clone(),
                wording: *number,
            }));
        } else {
            answers.push(Named::Several(shown));
        }
    }
    Ok(answers)
}

/// `add_wording`: the number `name` holds `wording` under, else a new one.
pub(super) fn add_wording(
    table: &mut NamesTable,
    name: &str,
    wording: &str,
) -> Result<NameRef, NameError> {
    let at = live(table, name)?;
    let name = &mut table.names[at];
    let wording_no = match name.number_of(wording) {
        Some(number) => number,
        None => {
            name.wordings.push(Some(wording.to_string()));
            (name.wordings.len() - 1) as WordingNo
        }
    };
    Ok(NameRef {
        name: name.id.clone(),
        wording: wording_no,
    })
}

/// `new_name`: one name, holding `wordings` as numbers 0 on.
pub(super) fn new_name(
    table: &mut NamesTable,
    category: Category,
    wordings: &[&str],
    alias: Option<&str>,
) -> Result<Vec<NameRef>, NameError> {
    if wordings.is_empty() {
        return Err(NameError::NoWording);
    }
    if let Some(alias) = alias {
        check_new_alias(table, alias, None)?;
    }
    let mut slots: Vec<Option<String>> = Vec::new();
    let mut numbers = Vec::with_capacity(wordings.len());
    for wording in wordings {
        let number = match slots.iter().position(|s| s.as_deref() == Some(*wording)) {
            Some(number) => number,
            None => {
                slots.push(Some((*wording).to_string()));
                slots.len() - 1
            }
        };
        numbers.push(number as WordingNo);
    }
    let at = push_name(table, category, slots, alias.map(str::to_string))?;
    let id = &table.names[at].id;
    Ok((numbers.into_iter())
        .map(|wording| NameRef {
            name: id.clone(),
            wording,
        })
        .collect())
}

/// Refuses an alias `name` (or a new name, for `None`) may not take.
fn check_new_alias(table: &NamesTable, alias: &str, name: Option<&str>) -> Result<(), NameError> {
    if !valid_alias(alias) {
        return Err(NameError::InvalidAlias);
    }
    match table.alias_holder(alias) {
        Some(by) if Some(by) != name => Err(NameError::AliasHeld {
            alias: alias.to_string(),
            by: by.to_string(),
        }),
        _ => Ok(()),
    }
}

/// `rename`. An alias `name` held before is taken back. Answers the alias
/// it had.
pub(super) fn rename(table: &mut NamesTable, name: &str, alias: &str) -> Result<String, NameError> {
    let at = live(table, name)?;
    check_new_alias(table, alias, Some(name))?;
    if table.names[at].alias == alias {
        return Ok(alias.to_string());
    }
    note_alias(table, alias);
    let changed = next(table);
    let name = &mut table.names[at];
    let taken_back = match name.earlier.iter().position(|earlier| earlier == alias) {
        Some(index) => {
            name.earlier.remove(index);
            true
        }
        None => false,
    };
    let old_alias = std::mem::replace(&mut name.alias, alias.to_string());
    name.earlier.push(old_alias.clone());
    name.custom = !(taken_back && parse_alias(alias).is_some());
    name.changed = changed;
    Ok(old_alias)
}

/// `set_category`: the name `name` shows as and every name whose links
/// pass through it. Answers each name it changed, with the category it
/// had.
pub(super) fn set_category(
    table: &mut NamesTable,
    name: &str,
    category: Category,
) -> Result<Vec<(NameId, Category)>, NameError> {
    live(table, name)?;
    let root = table.shown_id(name).unwrap_or(name).to_string();
    let mut from = Vec::new();
    for at in reached(table, &root) {
        // A member already forgotten keeps its category and alias, and is
        // no part of the step (Decision 83).
        if table.names[at].category == category || table.names[at].forgotten() {
            continue;
        }
        from.push((table.names[at].id.clone(), table.names[at].category));
        recategorize(table, at, category)?;
    }
    Ok(from)
}

/// One name to `category`: a generated alias stays when it is already of
/// that category (Decision 87), else becomes its latest earlier generated
/// alias of that category, else a new one.
fn recategorize(table: &mut NamesTable, at: usize, category: Category) -> Result<(), NameError> {
    let changed = next(table);
    let of = |alias: &str| parse_alias(alias).is_some_and(|(of, _)| of == category);
    if !table.names[at].custom && !of(&table.names[at].alias) {
        let earlier = &table.names[at].earlier;
        let taken_back = (earlier.iter().rposition(|alias| of(alias)))
            .map(|index| table.names[at].earlier.remove(index));
        let alias = match taken_back {
            Some(alias) => alias,
            None => give_alias(table, category)?,
        };
        let name = &mut table.names[at];
        let old = std::mem::replace(&mut name.alias, alias);
        name.earlier.push(old);
    }
    let name = &mut table.names[at];
    name.category = category;
    name.changed = changed;
    Ok(())
}

/// `merge`: sets the link and nothing else.
pub(super) fn merge(table: &mut NamesTable, name: &str, into: &str) -> Result<(), NameError> {
    let at = live(table, name)?;
    let into_at = live(table, into)?;
    if table.names[at].merged_into.is_some() {
        return Err(NameError::Merged(name.to_string()));
    }
    if table.shown_id(into) == Some(name) {
        return Err(NameError::SameGroup);
    }
    if table.names[at].category != table.names[into_at].category {
        return Err(NameError::OtherCategory);
    }
    let changed = next(table);
    let name = &mut table.names[at];
    name.merged_into = Some(into.to_string());
    name.changed = changed;
    Ok(())
}

/// `unmerge`: clears the link of `name`; names merged into it stay.
pub(super) fn unmerge(table: &mut NamesTable, name: &str) -> Result<NameId, NameError> {
    let at = live(table, name)?;
    let changed = next(table);
    let name = &mut table.names[at];
    let from = name.merged_into.take().ok_or(NameError::NotMerged)?;
    name.changed = changed;
    Ok(from)
}

/// `forget`: erases every wording of `name` and of each name whose links
/// pass through it; one with no slot gets an erased one.
pub(super) fn forget(table: &mut NamesTable, name: &str) -> Result<(), NameError> {
    index(table, name)?;
    for at in reached(table, name) {
        let name = &mut table.names[at];
        name.wordings.iter_mut().for_each(|slot| *slot = None);
        if name.wordings.is_empty() {
            name.wordings.push(None);
        }
    }
    Ok(())
}

/// `undo`: the step's opposite, while the table is as the step left it.
pub(super) fn undo(table: &mut NamesTable, step: &NameStep) -> Result<(), NameError> {
    unchanged_since(table, step)?;
    match &step.kind {
        // The step's own `custom` comes back (Decision 86).
        NameStepKind::Rename {
            name,
            from,
            to,
            from_custom,
            ..
        } => {
            alias_is(table, name, to)?;
            rename(table, name, from)?;
            set_custom(table, name, *from_custom)
        }
        NameStepKind::Category { name, from, to } => {
            group_is(table, name, from.iter().map(|(id, _)| (id, *to)))?;
            for (id, category) in from {
                let at = live(table, id)?;
                recategorize(table, at, *category)?;
            }
            Ok(())
        }
        NameStepKind::Merge { name, into } => {
            link_is(table, name, Some(into))?;
            unmerge(table, name).map(drop)
        }
        NameStepKind::Unmerge { name, from } => {
            link_is(table, name, None)?;
            merge(table, name, from)
        }
    }
}

/// `redo`: the step again, while the table is as the step found it.
pub(super) fn redo(table: &mut NamesTable, step: &NameStep) -> Result<(), NameError> {
    unchanged_since(table, step)?;
    match &step.kind {
        NameStepKind::Rename {
            name,
            from,
            to,
            to_custom,
            ..
        } => {
            alias_is(table, name, from)?;
            rename(table, name, to)?;
            set_custom(table, name, *to_custom)
        }
        NameStepKind::Category { name, from, to } => {
            group_is(table, name, from.iter().map(|(id, c)| (id, *c)))?;
            let changed = set_category(table, name, *to)?;
            let mut asked: Vec<_> = from.iter().map(|(id, _)| id).collect();
            let mut done: Vec<_> = changed.iter().map(|(id, _)| id).collect();
            asked.sort();
            done.sort();
            match asked == done {
                true => Ok(()),
                false => Err(NameError::Changed),
            }
        }
        NameStepKind::Merge { name, into } => {
            link_is(table, name, None)?;
            merge(table, name, into)
        }
        NameStepKind::Unmerge { name, from } => {
            link_is(table, name, Some(from))?;
            unmerge(table, name).map(drop)
        }
    }
}

/// `Changed` when a name the step checks changed after the revision the
/// step accepts for it; a name forgotten since is `Forgotten`, unknown
/// `Unknown`.
fn unchanged_since(table: &NamesTable, step: &NameStep) -> Result<(), NameError> {
    for id in step.kind.names() {
        let at = live(table, id)?;
        let accepted = step.at(id).ok_or(NameError::Changed)?;
        if table.names[at].changed > accepted {
            return Err(NameError::Changed);
        }
    }
    Ok(())
}

/// Gives `name` back the `custom` a step kept (Decision 86).
fn set_custom(table: &mut NamesTable, name: &str, custom: bool) -> Result<(), NameError> {
    let at = live(table, name)?;
    table.names[at].custom = custom;
    Ok(())
}

/// The `changed` of each name `kind` checks, in its order.
pub(super) fn changed_of(table: &NamesTable, kind: &NameStepKind) -> Vec<(NameId, u64)> {
    (kind.names().into_iter())
        .map(|id| {
            let changed = table.name(id).map_or(0, |name| name.changed);
            (id.clone(), changed)
        })
        .collect()
}

fn alias_is(table: &NamesTable, name: &str, alias: &str) -> Result<(), NameError> {
    let at = live(table, name)?;
    match table.names[at].alias == alias {
        true => Ok(()),
        false => Err(NameError::Changed),
    }
}

fn link_is(table: &NamesTable, name: &str, into: Option<&NameId>) -> Result<(), NameError> {
    let at = live(table, name)?;
    match table.names[at].merged_into.as_ref() == into {
        true => Ok(()),
        false => Err(NameError::Changed),
    }
}

/// The names a `set_category` of `name` reaches, leaving out those
/// forgotten, are exactly `group`, each of its category (Decision 83).
fn group_is<'a>(
    table: &NamesTable,
    name: &str,
    group: impl Iterator<Item = (&'a NameId, Category)>,
) -> Result<(), NameError> {
    live(table, name)?;
    let root = table.shown_id(name).unwrap_or(name);
    let mut reached: Vec<&str> = (reached(table, root).into_iter())
        .filter(|&at| !table.names[at].forgotten())
        .map(|at| table.names[at].id.as_str())
        .collect();
    let mut expected = Vec::new();
    for (id, category) in group {
        let at = live(table, id)?;
        if table.names[at].category != category {
            return Err(NameError::Changed);
        }
        expected.push(id.as_str());
    }
    reached.sort_unstable();
    expected.sort_unstable();
    match reached == expected {
        true => Ok(()),
        false => Err(NameError::Changed),
    }
}
