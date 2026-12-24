// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `registry list`, `registry check-form` and `plan`: the register's entries, what their
//! forms ask and what a selection would send.

use super::*;

fn matches_query(entry: &Entry, query: &str) -> bool {
    fn compact(text: &str) -> impl Iterator<Item = char> {
        text.chars().filter(|c| !c.is_whitespace())
    }
    query.is_empty()
        || [&entry.id, &entry.name, &entry.legal_entity]
            .iter()
            .any(|field| field.to_lowercase().contains(query))
        || entry
            .abn
            .as_deref()
            .is_some_and(|abn| compact(abn).eq(compact(query)))
}

pub(super) fn list_register(kind: Option<Kind>, query: &str, json: bool) -> Result<(), String> {
    let register = built_in_register()?;
    let query = query.trim().to_lowercase();
    let show_packs = kind.is_none() && query.is_empty();
    let mut entries = register
        .entries
        .values()
        .filter(|entry| {
            kind.is_none_or(|k| entry.kinds.contains(&k)) && matches_query(entry, &query)
        })
        .peekable();
    if json {
        let packs: Vec<Value> = register
            .packs
            .values()
            .filter(|_| show_packs)
            .map(|p| json!({ "id": p.id, "name": p.name, "description": p.description, "entries": p.entries }))
            .collect();
        let entries: Vec<Value> = entries
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.name,
                    "kinds": e.kinds,
                    "overseas": e.is_overseas(),
                    "obsolete": e.obsolete.is_some(),
                })
            })
            .collect();
        println!("{}", json!({ "packs": packs, "entries": entries }));
        return Ok(());
    }
    for pack in register.packs.values().filter(|_| show_packs) {
        println!(
            "pack    {}: {} ({} entries)",
            pack.id,
            pack.description,
            pack.entries.len()
        );
    }
    if !query.is_empty() && entries.peek().is_none() {
        eprintln!("No matching entries.");
    }
    for entry in entries {
        println!("entry   {}: {}", entry.id, entry.name);
    }
    Ok(())
}

/// The most of a saved form page `registry check-form` reads.
const MAX_PAGE: u64 = 5 * 1024 * 1024;
/// Characters of a field's name or label `registry check-form` shows.
const MAX_LABEL: usize = 60;

/// A form's address and the levers the register says it carries.
type FormLevers = (String, Vec<Lever>);
/// A register entry and the forms of it to show.
type EntryForms<'a> = (&'a Entry, Vec<FormLevers>);

pub(super) fn check_form(target: &str, page: Option<&Path>, json: bool) -> Result<(), String> {
    show_form(&built_in_register()?, target, page, json)
}

/// `registry check-form` against `register`.
pub(super) fn show_form(
    register: &Register,
    target: &str,
    page: Option<&Path>,
    json: bool,
) -> Result<(), String> {
    let entries = form_target(register, target)?;
    let page = page.map(read_page).transpose()?;
    if json {
        println!("{}", form_json(&entries, page.as_ref()));
        return Ok(());
    }
    if entries.is_empty() {
        println!(
            "This exact address is not in the register. Check the form address, including any query or fragment."
        );
        println!("Form: {}", printable(target, false));
    }
    for (entry, forms) in &entries {
        print!("{}", entry_text(entry, forms));
    }
    match &page {
        None => println!(
            "Save the form page from your browser and add --page <file> to list what it asks of you."
        ),
        Some(page) => print_form_page(page),
    }
    println!(
        "HadesHelm sent nothing and read no profile. The list omits hidden sections. \
         Hidden or linked prompts can still trigger a warning. Check the live form for fields \
         added by scripts, inside frames or on later pages."
    );
    Ok(())
}

/// The entries `target` names (an entry ID, or the address of a form they share) and the
/// forms of each to show: none for an address outside the register. Refuses an address
/// that is not http or https.
fn form_target<'a>(register: &'a Register, target: &str) -> Result<Vec<EntryForms<'a>>, String> {
    if !target.contains(':') {
        let entry = register.entries.get(target).ok_or_else(|| {
            format!(
                "no register entry `{}`; `hadeshelm registry list --query <name>` finds one",
                printable(target, false)
            )
        })?;
        return Ok(vec![(entry, forms_of(entry))]);
    }
    let scheme = target
        .split_once("://")
        .map(|(s, _)| s.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("http" | "https")) {
        return Err(format!(
            "`{}` is not an http or https address",
            printable(target, false)
        ));
    }
    let wanted = address_key(target);
    Ok(register
        .entries
        .values()
        .filter_map(|entry| {
            let mut forms = forms_of(entry);
            forms.retain(|(url, _)| address_key(url) == wanted);
            (!forms.is_empty()).then_some((entry, forms))
        })
        .collect())
}

/// An entry's web forms, then its page to check unless that is one of them.
fn forms_of(entry: &Entry) -> Vec<FormLevers> {
    let mut forms: Vec<FormLevers> = entry
        .channels
        .iter()
        .filter(|c| c.kind == ChannelKind::WebForm)
        .map(|c| (c.address.clone(), c.levers.clone()))
        .collect();
    if let Some(check) = &entry.manual_check {
        let key = address_key(&check.url);
        if forms.iter().all(|(url, _)| address_key(url) != key) {
            forms.push((check.url.clone(), Vec::new()));
        }
    }
    forms
}

/// An address with its scheme and host in lowercase and no trailing `/`, so that
/// addresses differing only there compare equal.
fn address_key(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    format!(
        "{}://{}{}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase(),
        path.strip_suffix('/').unwrap_or(path)
    )
}

/// Read a saved form page, refusing one over [`MAX_PAGE`], in UTF-16, holding an escape
/// byte or saved as a single file (MHTML).
fn read_page(path: &Path) -> Result<form::FormPage, String> {
    use std::io::Read;
    let name = printable(&path.to_string_lossy(), false);
    let cannot = |e: std::io::Error| format!("cannot read {name}: {e}");
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(cannot)?
        .take(MAX_PAGE + 1)
        .read_to_end(&mut bytes)
        .map_err(cannot)?;
    if bytes.len() as u64 > MAX_PAGE {
        return Err(format!(
            "{name} is over 5 MiB. Save the form page as HTML only."
        ));
    }
    // HTML holds no NUL byte; UTF-16 text holds one in every other byte of its markup. An
    // ISO-2022 page's escape sequences vanish as a browser decodes it, even inside a tag.
    if bytes.starts_with(&[0xFE, 0xFF])
        || bytes.starts_with(&[0xFF, 0xFE])
        || bytes.contains(&0)
        || bytes.contains(&0x1B)
    {
        return Err(format!(
            "{name} is not UTF-8 text suitable for review. Save the form page again as HTML in UTF-8."
        ));
    }
    // A page saved as a single file is MHTML: mail headers, then quoted-printable HTML.
    let start = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    if start.trim_ascii_start().first().is_some_and(|&b| b != b'<') {
        return Err(format!(
            "{name} does not start with an HTML tag. For a single-file MHTML archive, save the form page again as 'HTML only' or 'complete'."
        ));
    }
    let html = std::str::from_utf8(start).map_err(|_| {
        format!("{name} is not UTF-8 text. Save the form page again as HTML in UTF-8.")
    })?;
    Ok(form::read(html))
}

/// Text from a saved page as it may be shown: each control, bidirectional and line
/// separator character, and the invisible or blank-looking ones listed below, written as
/// its `\u{..}` escape and each run of other whitespace as one space, so the page can
/// neither forge nor hide nor reorder a line, cut at [`MAX_LABEL`] characters.
fn visible(text: &str) -> String {
    printable(text, true)
}

// Unicode 17 Default_Ignorable_Code_Point, except variation selectors, plus
// controls, line separators and the blank braille pattern.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fff8}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e00ff}'
                | '\u{e01f0}'..='\u{e0fff}'
        )
}

// Start the preview at the prompt. A selector without a base or a run of hidden
// characters can otherwise push all the readable text past the limit.
fn label_text(label: &str) -> &str {
    label.trim_start_matches(|c: char| {
        c.is_whitespace()
            || hidden(c)
            || matches!(c, '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
    })
}

/// Escape control characters even in arguments. Keep the full path or URL intact.
pub(super) fn printable(text: &str, field: bool) -> String {
    let mut shown = String::new();
    let mut space = false;
    let mut left = if field { MAX_LABEL } else { usize::MAX };
    for c in text.chars() {
        if left == 0 {
            break;
        }
        // A saved form can rely on a private font that the terminal lacks.
        let private = matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}');
        let escaped = hidden(c) || field && private;
        if escaped {
            let escape = c.escape_unicode();
            if escape.len() > left {
                shown.push('…');
                break;
            }
            left -= escape.len();
            shown.extend(escape);
        } else {
            if field && space && c.is_whitespace() {
                continue;
            }
            shown.push(if field && c.is_whitespace() { ' ' } else { c });
            left -= 1;
        }
        space = !escaped && c.is_whitespace();
    }
    shown
}

struct GroupedField<'a> {
    asked: &'a form::Asked,
    required: bool,
    options: usize,
}

/// Merge identical classified rows matching `(element, name, kind, label, personal)` when
/// `name` is non-empty (such as repeated radio-group options), preserving first-seen order.
fn group_fields(fields: &[form::Asked]) -> Vec<GroupedField<'_>> {
    use std::collections::HashMap;
    let mut grouped: Vec<GroupedField<'_>> = Vec::with_capacity(fields.len());
    let mut index: HashMap<(&str, &str, &str, &str, Option<form::Personal>), usize> =
        HashMap::with_capacity(fields.len());
    for asked in fields {
        if !asked.field.name.is_empty() {
            let key = (
                asked.field.element.as_str(),
                asked.field.name.as_str(),
                asked.field.kind.as_str(),
                asked.field.label.as_str(),
                asked.personal,
            );
            if let Some(&pos) = index.get(&key) {
                grouped[pos].required |= asked.field.required;
                grouped[pos].options += 1;
                continue;
            }
            index.insert(key, grouped.len());
        }
        grouped.push(GroupedField {
            asked,
            required: asked.field.required,
            options: 1,
        });
    }
    grouped
}

fn format_grouped_field(group: &GroupedField<'_>) -> String {
    let asked = group.asked;
    let field = &asked.field;
    let quote = |s: &str| format!("'{}'", visible(s).replace('\'', "''"));
    let prompt = label_text(&field.label);
    let label = if prompt.is_empty() {
        String::new()
    } else {
        format!(" {}", quote(prompt))
    };
    let options = if group.options > 1 {
        format!(" ({} options)", group.options)
    } else {
        String::new()
    };
    let required = if group.required { ", required" } else { "" };
    let personal = match asked.personal {
        Some(_) if field.kind == "file" => ", file upload".to_owned(),
        Some(p) => format!(", asks for {}", named(p)),
        None => String::new(),
    };
    let name = if field.name.is_empty() {
        "(no name)".to_owned()
    } else {
        quote(&field.name)
    };
    let row = format!("  {name}{label}{options}{required}{personal}");
    if !label.is_empty() && row.chars().count() > 78 {
        format!("  {name}{options}{required}{personal}\n    Label:{label}")
    } else {
        row
    }
}

fn print_form_page(page: &form::FormPage) {
    let grouped = group_fields(&page.fields);
    println!("Fields in the saved page: {}", grouped.len());
    for group in &grouped {
        println!("{}", format_grouped_field(group));
    }
    let unlabelled = grouped
        .iter()
        .filter(|group| label_text(&group.asked.field.label).is_empty())
        .count();
    if unlabelled > 0 {
        println!("Fields with no label text found: {unlabelled}");
        println!("Check the prompts on the live form, including headings and table cells.");
    }
    if page.fields.is_empty() {
        println!(
            "  none found: a script may draw the form or a frame may hold it. Save the page again once the form shows."
        );
    }
    if let n @ 1.. = page.frames {
        println!("Text matches for frame tags: {n} (includes comments, scripts and templates)");
    }
    let personal: Vec<String> = page
        .personal()
        .into_iter()
        .map(|p| match p {
            form::Personal::IdentityDocument => "identity document or file upload".to_owned(),
            _ => named(p),
        })
        .collect();
    let listed = if personal.is_empty() {
        "none found".to_owned()
    } else {
        personal.join(", ")
    };
    // A form can ask for more than its saved page shows, so a miss is never a 'no'.
    let found = |answer: form::Answer| match answer {
        form::Answer::Yes => "yes",
        form::Answer::Unclear => "unclear: open the page and look for it yourself",
        form::Answer::NoneFound => "none found in the saved page",
    };
    println!("Personal details and uploads found: {listed}");
    println!("Password field: {}", found(page.account));
    println!(
        "Identity document or file upload: {}",
        found(page.identity_document)
    );
}

/// An entry in `registry check-form`: its forms, then its warnings.
pub(super) fn entry_text(entry: &Entry, forms: &[FormLevers]) -> String {
    let mut text = format!("{}: {}\n", entry.id, entry.name);
    if forms.is_empty() {
        text += "The register has no web form for this business.\n";
    }
    for (url, levers) in forms {
        text += &format!("Form: {url}\n");
        if levers.is_empty() {
            text += "  carries no request in the register\n";
        }
        for lever in levers {
            let law = law::law(*lever);
            text += &format!("  {}: {} ({})\n", lever.name(), law.title, law.provision);
        }
    }
    for warning in entry_warnings(entry) {
        text += &format!("warning: {warning}\n");
    }
    text
}

/// What the register says to watch for on `entry`'s forms. Built from the register entry
/// alone, never from a profile or a saved page.
pub(super) fn entry_warnings(entry: &Entry) -> Vec<String> {
    let mut warnings = Vec::new();
    match entry.identity_document {
        Some(register::IdentityDocument::Conditional) => warnings.push(format!(
            "the register says {} may ask for an identity document, such as when it cannot \
             match you to its records. The form may not show this step.",
            entry.id
        )),
        Some(register::IdentityDocument::Always) => warnings.push(format!(
            "the register says {} always asks for an identity document before it acts on a \
             request, even if the form shows no upload.",
            entry.id
        )),
        Some(register::IdentityDocument::Never) | None => {}
    }
    if !entry.unconfirmed_form_fields.is_empty() {
        warnings.push(format!(
            "the register has not confirmed that {}'s live form still asks for: {}. \
             Check what the form asks for and why before you fill it in.",
            entry.id,
            field_names(&entry.unconfirmed_form_fields)
        ));
    }
    warnings
}

/// An entry in `registry check-form --json`: its forms, and its warnings when it has any.
fn entry_json(entry: &Entry, forms: &[FormLevers]) -> Value {
    let forms: Vec<Value> = forms
        .iter()
        .map(|(url, levers)| {
            let levers: Vec<Value> = levers
                .iter()
                .map(|l| json!({ "lever": l, "title": law::law(*l).title, "provision": law::law(*l).provision }))
                .collect();
            json!({ "url": url, "levers": levers })
        })
        .collect();
    let mut obj = json!({ "id": entry.id, "name": entry.name, "forms": forms });
    let warnings = entry_warnings(entry);
    if !warnings.is_empty() {
        obj["warnings"] = json!(warnings);
    }
    obj
}

pub(super) fn form_json(entries: &[EntryForms<'_>], page: Option<&form::FormPage>) -> Value {
    let entries: Vec<Value> = entries
        .iter()
        .map(|(entry, forms)| entry_json(entry, forms))
        .collect();
    let page = page.map(|page| {
        let fields: Vec<Value> = group_fields(&page.fields)
            .into_iter()
            .map(|g| {
                let a = g.asked;
                let mut obj = json!({
                    "name": visible(&a.field.name),
                    "label": visible(label_text(&a.field.label)),
                    "element": a.field.element,
                    "type": visible(&a.field.kind),
                    "required": g.required,
                    "personal": a.personal,
                });
                if g.options > 1 {
                    obj["options"] = json!(g.options);
                }
                obj
            })
            .collect();
        // `true` when found, `"unclear"` when the person should read the page, else `null`:
        // the saved page cannot show that the form needs none.
        let found = |answer: form::Answer| match answer {
            form::Answer::Yes => json!(true),
            form::Answer::Unclear => json!("unclear"),
            form::Answer::NoneFound => Value::Null,
        };
        json!({
            "fields": fields,
            "personal": page.personal(),
            "account": found(page.account),
            "identity_document": found(page.identity_document),
            "frames": page.frames,
        })
    });
    json!({ "entries": entries, "page": page })
}

pub(super) fn show_plan(selection: &Selection, exclude: &[String]) -> Result<(), String> {
    let register = built_in_register()?;
    let steps = plan::plan_excluding(&register, selection, exclude)?;
    for step in &steps {
        match step {
            Step::Letter {
                entry,
                channel,
                levers,
            } => {
                println!(
                    "letter  {}  by {} to {}",
                    entry.id,
                    channel.kind.label(),
                    channel.address
                );
                for &lever in levers {
                    let row = law::law(lever);
                    println!(
                        "    {} ({}; {})",
                        lever.name(),
                        row.provision,
                        deadline_summary(row.deadline)
                    );
                }
                println!("    details used: {}", field_names(&entry.identity_fields));
            }
            Step::Overseas { entry } => print_overseas(entry),
            Step::Skip { entry, reason } => println!("skip    {}: {reason}", entry.id),
        }
    }
    access_warning(selection);
    Ok(())
}

pub(super) fn show_plan_json(selection: &Selection, exclude: &[String]) -> Result<(), String> {
    let register = built_in_register()?;
    let steps: Vec<Value> = plan::plan_excluding(&register, selection, exclude)?
        .iter()
        .map(step_json)
        .collect();
    let warnings: Vec<&str> = access_warning_text(selection).into_iter().collect();
    println!("{}", json!({ "steps": steps, "warnings": warnings }));
    Ok(())
}

pub(super) fn step_json(step: &Step) -> Value {
    match step {
        Step::Letter {
            entry,
            channel,
            levers,
        } => {
            let levers: Vec<Value> = levers
                .iter()
                .map(|&lever| {
                    let row = law::law(lever);
                    json!({
                        "lever": lever.name(),
                        "provision": row.provision,
                        "deadline": deadline_summary(row.deadline),
                    })
                })
                .collect();
            let details: Vec<&str> = entry
                .identity_fields
                .iter()
                .map(|&f| field_name(f))
                .collect();
            json!({
                "action": "letter",
                "entry": entry.id,
                "channel": channel.kind.label(),
                "address": channel.address,
                "levers": levers,
                "details_used": details,
            })
        }
        Step::Overseas { entry } => json!({
            "action": "manual",
            "entry": entry.id,
            "note": OVERSEAS_NOTE,
            "page_step": overseas_look(entry),
            "page": overseas_check(entry),
            "forms": overseas_forms(entry),
            "emails": overseas_channels(entry, ChannelKind::Email),
            "effort": effort_name(entry),
        }),
        Step::Skip { entry, reason } => json!({
            "action": "skip",
            "entry": entry.id,
            "reason": reason,
        }),
    }
}

pub(super) fn overseas_check(entry: &Entry) -> &str {
    entry.manual_check.as_ref().map_or("", |m| m.url.as_str())
}

pub(super) fn overseas_channels(entry: &Entry, kind: ChannelKind) -> Vec<&str> {
    entry
        .channels
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| c.address.as_str())
        .collect()
}

pub(super) fn overseas_forms(entry: &Entry) -> Vec<&str> {
    overseas_channels(entry, ChannelKind::WebForm)
}

pub(super) fn effort_name(entry: &Entry) -> String {
    format!("{:?}", entry.effort).to_lowercase()
}

pub(super) fn overseas_look(entry: &Entry) -> &'static str {
    if entry.kinds.contains(&Kind::PeopleSearch) {
        "Search for yourself at"
    } else {
        "See"
    }
}

pub(super) fn print_overseas(entry: &Entry) {
    let forms = overseas_forms(entry);
    let how = if forms.is_empty() {
        format!(
            "email its own opt-out address {}",
            overseas_channels(entry, ChannelKind::Email).join(" or ")
        )
    } else {
        format!(
            "use its own opt-out or privacy request form at {}",
            forms.join(" or ")
        )
    };
    println!(
        "manual  {}: {OVERSEAS_NOTE} {} {}, then {how} (effort: {}).",
        entry.id,
        overseas_look(entry),
        overseas_check(entry),
        effort_name(entry)
    );
}

pub(super) fn access_warning_text(selection: &Selection) -> Option<&'static str> {
    let access = [Lever::App12, Lever::S20rAccess, Lever::S21tAccess];
    selection
        .levers
        .iter()
        .any(|l| access.contains(l))
        .then_some(
            "access requests return personal information. Make them only about yourself; \
             requesting someone else's information may be an offence.",
        )
}

pub(super) fn access_warning(selection: &Selection) {
    if let Some(text) = access_warning_text(selection) {
        println!("warning: {text}");
    }
}

pub(super) fn field_names(fields: &[IdentityField]) -> String {
    let names: Vec<&str> = fields.iter().map(|&f| field_name(f)).collect();
    names.join(", ")
}

pub(super) fn field_name(field: IdentityField) -> &'static str {
    match field {
        IdentityField::FullName => "full name",
        IdentityField::AliasNames => "other names",
        IdentityField::Email => "email",
        IdentityField::Phone => "phone",
        IdentityField::DateOfBirth => "date of birth",
        IdentityField::Address => "address",
        IdentityField::PreviousAddresses => "previous addresses",
        IdentityField::Postcode => "postcode",
    }
}

pub(super) fn deadline_summary(deadline: Deadline) -> String {
    match deadline {
        Deadline::DaysAfter(n) | Deadline::DaysStarting(n) => format!("{n} days"),
        Deadline::BusinessDays(n) => format!("{n} business days"),
        Deadline::Reasonable {
            guide_days: Some(n),
        } => format!("a reasonable period, OAIC guide {n} days"),
        Deadline::Reasonable { guide_days: None } => "a reasonable period".to_owned(),
        Deadline::NotStated => "no time set".to_owned(),
    }
}
