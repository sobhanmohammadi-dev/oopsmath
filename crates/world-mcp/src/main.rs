//! `world-mcp`: an MCP server and command-line tool for building Rustcraft worlds.
//!
//! It edits a world plan (`docs/reference/world-mcp.md`), the JSON file the game loads with
//! `--world-builder world.plan.json` or as `assets/content/world.plan.json`. The same tools are
//! served to an MCP client over stdio (`serve`) and called from a shell (`call`).

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use rasa::Rule;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A box of blocks, both corners inclusive. `air` clears the cells.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct PlanBox {
    from: [i32; 3],
    to: [i32; 3],
    block: String,
}

/// One block. `air` clears the cell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct PlanBlock {
    at: [i32; 3],
    block: String,
}

/// A dummy of the plan.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct PlanDummy {
    at: [i32; 3],
    #[serde(default = "default_skin")]
    skin: String,
    #[serde(default = "default_animation")]
    animation: String,
    #[serde(default)]
    texts: BTreeMap<String, String>,
}

fn default_skin() -> String {
    "Wanderer".to_string()
}

fn default_animation() -> String {
    "idle".to_string()
}

/// A world plan, the same JSON format the game compiles (`shared::world::plan`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Plan {
    #[serde(default)]
    name: String,
    #[serde(default)]
    boxes: Vec<PlanBox>,
    #[serde(default)]
    blocks: Vec<PlanBlock>,
    #[serde(default)]
    dummies: Vec<PlanDummy>,
    #[serde(default)]
    breakable: Vec<[i32; 3]>,
    #[serde(default)]
    placeable: Vec<[i32; 3]>,
    #[serde(default)]
    rules: Vec<Rule>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            name: "World".to_string(),
            boxes: Vec::new(),
            blocks: Vec::new(),
            dummies: Vec::new(),
            breakable: Vec::new(),
            placeable: Vec::new(),
            rules: Vec::new(),
        }
    }
}

impl Plan {
    fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|err| format!("{} is not a world plan: {err}", path.display())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("cannot read {}: {err}", path.display())),
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::write(path, format!("{text}\n"))
            .map_err(|err| format!("cannot write {}: {err}", path.display()))
    }
}

/// A point: `[x, y, z]` or `{ "x": .., "y": .., "z": .. }`.
fn point(value: &Value, what: &str) -> Result<[i32; 3], String> {
    if let Some(items) = value.as_array() {
        if items.len() == 3 {
            return Ok([
                whole(&items[0], what)?,
                whole(&items[1], what)?,
                whole(&items[2], what)?,
            ]);
        }
    }
    if let Some(map) = value.as_object() {
        return Ok([
            whole(
                map.get("x").ok_or_else(|| format!("{what} has no x"))?,
                what,
            )?,
            whole(
                map.get("y").ok_or_else(|| format!("{what} has no y"))?,
                what,
            )?,
            whole(
                map.get("z").ok_or_else(|| format!("{what} has no z"))?,
                what,
            )?,
        ]);
    }
    Err(format!("{what} must be [x, y, z] or {{x, y, z}}"))
}

fn whole(value: &Value, what: &str) -> Result<i32, String> {
    if let Some(n) = value.as_i64() {
        return i32::try_from(n).map_err(|_| format!("{what} is out of range"));
    }
    if let Some(n) = value.as_f64() {
        if n.fract() == 0.0 && n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX) {
            return Ok(n as i32);
        }
    }
    Err(format!("{what} must be a whole number"))
}

fn text_arg<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

fn required_text<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    text_arg(args, name).ok_or_else(|| format!("missing text argument {name:?}"))
}

fn box_arg(args: &Value) -> Result<([i32; 3], [i32; 3]), String> {
    let from = point(args.get("from").ok_or("missing \"from\"")?, "\"from\"")?;
    let to = point(args.get("to").ok_or("missing \"to\"")?, "\"to\"")?;
    Ok((from, to))
}

fn each_cell(from: [i32; 3], to: [i32; 3], mut f: impl FnMut([i32; 3])) {
    let min = [from[0].min(to[0]), from[1].min(to[1]), from[2].min(to[2])];
    let max = [from[0].max(to[0]), from[1].max(to[1]), from[2].max(to[2])];
    for x in min[0]..=max[0] {
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                f([x, y, z]);
            }
        }
    }
}

fn validate_rule_source(source: &str) -> Result<(), String> {
    rasa::parse(source)
        .map(|_| ())
        .map_err(|err| format!("Rasa error: {err}"))
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').chars().take(48).collect()
}

fn unique_rule_id(plan: &Plan, wanted: Option<&str>, name: &str) -> String {
    let base = wanted
        .map(slug)
        .filter(|base| !base.is_empty())
        .unwrap_or_else(|| slug(name))
        .chars()
        .take(48)
        .collect::<String>();
    let base = if base.is_empty() {
        "rule".to_string()
    } else {
        base
    };
    if !plan.rules.iter().any(|rule| rule.id == base) {
        return base;
    }
    (2..)
        .map(|suffix| format!("{base}-{suffix}"))
        .find(|id| !plan.rules.iter().any(|rule| &rule.id == id))
        .unwrap()
}

/// Runs one tool of the server against the plan at `path`.
fn run_tool(path: &Path, name: &str, args: &Value) -> Result<Value, String> {
    if name == "load_plan" {
        let source = required_text(args, "path")?;
        let plan = Plan::load(Path::new(source))?;
        plan.save(path)?;
        return Ok(summary(&plan));
    }
    let mut plan = Plan::load(path)?;
    let result = match name {
        "plan_summary" => summary(&plan),
        "set_block" => {
            let at = point(args.get("at").ok_or("missing \"at\"")?, "\"at\"")?;
            let block = required_text(args, "block")?.trim().to_ascii_lowercase();
            if let Some(existing) = plan.blocks.iter_mut().find(|entry| entry.at == at) {
                existing.block = block;
            } else {
                plan.blocks.push(PlanBlock { at, block });
            }
            json!({ "at": at, "block": plan.blocks.iter().find(|e| e.at == at).unwrap().block })
        }
        "fill_box" => {
            let (from, to) = box_arg(args)?;
            let block = required_text(args, "block")?.trim().to_ascii_lowercase();
            plan.boxes.push(PlanBox { from, to, block });
            json!({ "from": from, "to": to, "block": plan.boxes.last().unwrap().block })
        }
        "clear_box" => {
            let (from, to) = box_arg(args)?;
            plan.boxes.push(PlanBox {
                from,
                to,
                block: "air".to_string(),
            });
            json!({ "from": from, "to": to, "block": "air" })
        }
        "add_dummy" => {
            let at = point(args.get("at").ok_or("missing \"at\"")?, "\"at\"")?;
            let skin = text_arg(args, "skin").unwrap_or("Wanderer").to_string();
            let animation = text_arg(args, "animation").unwrap_or("idle").to_string();
            let texts: BTreeMap<String, String> = match args.get("texts") {
                Some(value) => serde_json::from_value(value.clone())
                    .map_err(|err| format!("\"texts\" must map language codes to texts: {err}"))?,
                None => BTreeMap::new(),
            };
            let dummy = PlanDummy {
                at,
                skin,
                animation,
                texts,
            };
            plan.dummies.retain(|existing| existing.at != at);
            plan.dummies.push(dummy);
            json!({ "at": at, "dummies": plan.dummies.len() })
        }
        "mark_break" | "mark_place" => {
            let (from, to) = box_arg(args)?;
            let marks = if name == "mark_break" {
                &mut plan.breakable
            } else {
                &mut plan.placeable
            };
            let before = marks.len();
            each_cell(from, to, |at| {
                if !marks.contains(&at) {
                    marks.push(at);
                }
            });
            json!({ "from": from, "to": to, "marked": marks.len() - before, "total": marks.len() })
        }
        "list_rules" => {
            let rules: Vec<Value> = plan
                .rules
                .iter()
                .map(|rule| {
                    json!({
                        "id": rule.id,
                        "name": rule.name,
                        "enabled": rule.enabled,
                        "source": rule.source,
                    })
                })
                .collect();
            json!({ "rules": rules })
        }
        "add_rule" => {
            let source = required_text(args, "source")?.to_string();
            validate_rule_source(&source)?;
            let name = text_arg(args, "name").unwrap_or("Rule").to_string();
            let id = unique_rule_id(&plan, text_arg(args, "id"), &name);
            let enabled = args.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let rule = Rule {
                id: id.clone(),
                name,
                source,
                enabled,
            };
            plan.rules.push(rule);
            json!({ "id": id, "rules": plan.rules.len() })
        }
        "update_rule" => {
            let id = required_text(args, "id")?;
            let Some(rule) = plan.rules.iter_mut().find(|rule| rule.id == id) else {
                return Err(format!("no rule with id {id:?}"));
            };
            if let Some(source) = text_arg(args, "source") {
                validate_rule_source(source)?;
                rule.source = source.to_string();
            }
            if let Some(name) = text_arg(args, "name") {
                rule.name = name.to_string();
            }
            if let Some(enabled) = args.get("enabled").and_then(Value::as_bool) {
                rule.enabled = enabled;
            }
            let rule = rule.clone();
            json!({
                "id": rule.id,
                "name": rule.name,
                "enabled": rule.enabled,
                "source": rule.source,
            })
        }
        "remove_rule" => {
            let id = required_text(args, "id")?;
            let before = plan.rules.len();
            plan.rules.retain(|rule| rule.id != id);
            if plan.rules.len() == before {
                return Err(format!("no rule with id {id:?}"));
            }
            json!({ "removed": id, "rules": plan.rules.len() })
        }
        "validate_rasa" => {
            let source = required_text(args, "source")?;
            validate_rule_source(source)?;
            json!({ "ok": true })
        }
        "save_plan" => {
            if let Some(target) = text_arg(args, "path") {
                plan.save(Path::new(target))?;
                return Ok(json!({ "saved": target }));
            }
            plan.save(path)?;
            return Ok(json!({ "saved": path.display().to_string() }));
        }
        other => return Err(format!("unknown tool {other:?}")),
    };
    if !matches!(name, "plan_summary" | "list_rules" | "validate_rasa") {
        plan.save(path)?;
    }
    Ok(result)
}

fn summary(plan: &Plan) -> Value {
    let mut min = [i32::MAX; 3];
    let mut max = [i32::MIN; 3];
    let mut widen = |at: [i32; 3]| {
        for axis in 0..3 {
            min[axis] = min[axis].min(at[axis]);
            max[axis] = max[axis].max(at[axis]);
        }
    };
    for entry in &plan.boxes {
        widen(entry.from);
        widen(entry.to);
    }
    for entry in &plan.blocks {
        widen(entry.at);
    }
    for entry in &plan.dummies {
        widen(entry.at);
    }
    let bounds = if min[0] <= max[0] {
        json!({ "min": min, "max": max })
    } else {
        Value::Null
    };
    json!({
        "name": plan.name,
        "bounds": bounds,
        "boxes": plan.boxes.len(),
        "blocks": plan.blocks.len(),
        "dummies": plan.dummies.len(),
        "breakable": plan.breakable.len(),
        "placeable": plan.placeable.len(),
        "rules": plan.rules.iter().map(|rule| json!({
            "id": rule.id,
            "name": rule.name,
            "enabled": rule.enabled,
        })).collect::<Vec<_>>(),
    })
}

fn point_schema(what: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "integer" },
        "minItems": 3,
        "maxItems": 3,
        "description": what,
    })
}

fn tools() -> Value {
    json!([
        {
            "name": "plan_summary",
            "description": "Show the name, bounds, counts and rule ids of the world plan.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "set_block",
            "description": "Place one block at a cell, by content name (for example oak_planks or stone); air clears the cell.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "at": point_schema("[x, y, z]"),
                    "block": { "type": "string", "description": "Block content name, or air." }
                },
                "required": ["at", "block"]
            }
        },
        {
            "name": "fill_box",
            "description": "Fill an inclusive box of cells with a block by content name.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": point_schema("First corner [x, y, z]"),
                    "to": point_schema("Second corner [x, y, z]"),
                    "block": { "type": "string", "description": "Block content name, or air." }
                },
                "required": ["from", "to", "block"]
            }
        },
        {
            "name": "clear_box",
            "description": "Clear an inclusive box of cells (sets them to air).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": point_schema("First corner [x, y, z]"),
                    "to": point_schema("Second corner [x, y, z]")
                },
                "required": ["from", "to"]
            }
        },
        {
            "name": "add_dummy",
            "description": "Place a dummy with a skin, an animation and texts by language. It says its text over its head and opens a panel when clicked.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "at": point_schema("[x, y, z]"),
                    "skin": { "type": "string", "description": "One of Wanderer, Miner, Gardener, Sailor, Scholar, Ranger, Smith, Baker, Guard, Courier, Healer, Fisher." },
                    "animation": { "type": "string", "description": "idle, wave, bow, cheer, dance or point." },
                    "texts": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Texts by language code, such as en, fr, pt."
                    }
                },
                "required": ["at"]
            }
        },
        {
            "name": "mark_break",
            "description": "Mark the cells of an inclusive box that a practice player may break.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": point_schema("First corner [x, y, z]"),
                    "to": point_schema("Second corner [x, y, z]")
                },
                "required": ["from", "to"]
            }
        },
        {
            "name": "mark_place",
            "description": "Mark the cells of an inclusive box that a practice player may put a block on.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": point_schema("First corner [x, y, z]"),
                    "to": point_schema("Second corner [x, y, z]")
                },
                "required": ["from", "to"]
            }
        },
        {
            "name": "list_rules",
            "description": "List the Rasa rules of the plan with their ids, names and sources.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "add_rule",
            "description": "Add a Rasa rule. The source is checked and an error gives the line and column. It runs every second while enabled.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Rule id; made from the name when absent." },
                    "name": { "type": "string", "description": "Rule name shown in the rulebook." },
                    "source": { "type": "string", "description": "The Rasa rule: if <condition>: <actions separated by ;>" },
                    "enabled": { "type": "boolean" }
                },
                "required": ["source"]
            }
        },
        {
            "name": "update_rule",
            "description": "Change the source, the name or the enabled flag of a rule by id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "source": { "type": "string" },
                    "enabled": { "type": "boolean" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "remove_rule",
            "description": "Remove a rule by id.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            }
        },
        {
            "name": "validate_rasa",
            "description": "Check that a Rasa rule parses; returns ok or the error with its position.",
            "inputSchema": {
                "type": "object",
                "properties": { "source": { "type": "string" } },
                "required": ["source"]
            }
        },
        {
            "name": "save_plan",
            "description": "Save the plan to its file, or to another path.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "load_plan",
            "description": "Load a world plan JSON file into the current plan file.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        }
    ])
}

fn read_message(line: &str) -> Result<Value, String> {
    serde_json::from_str(line).map_err(|err| format!("invalid JSON: {err}"))
}

/// One JSON-RPC message of the MCP streamable HTTP transport or of stdio.
fn handle_message(path: &Path, message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    if id.is_none() {
        // notification, such as notifications/initialized
        return None;
    }
    let id = id.unwrap();
    let reply = |result: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    let error = |code: i64, message: String| {
        Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }))
    };
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            reply(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "rustcraft-world-mcp", "version": env!("CARGO_PKG_VERSION") }
            }))
        }
        "ping" => reply(json!({})),
        "tools/list" => reply(json!({ "tools": tools() })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return error(-32602, "tools/call needs a tool name".into());
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match run_tool(path, name, &args) {
                Ok(value) => reply(json!({
                    "content": [{ "type": "text", "text": value.to_string() }],
                    "structuredContent": value,
                    "isError": false
                })),
                Err(message) => reply(json!({
                    "content": [{ "type": "text", "text": message }],
                    "isError": true
                })),
            }
        }
        other => error(-32601, format!("unknown method {other:?}")),
    }
}

fn serve(path: &Path) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let reply = match read_message(line) {
            Ok(message) => handle_message(path, &message),
            Err(message) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": message }
            })),
        };
        if let Some(reply) = reply {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn usage() -> String {
    "world-mcp: build Rustcraft worlds through MCP or the command line.\n\n\
     Usage:\n  \
       world-mcp serve [--plan FILE]         serve MCP over stdio\n  \
       world-mcp call TOOL [JSON] [--plan FILE]   call one tool and print its JSON\n  \
       world-mcp tools                       list the tools\n\n\
     The default plan file is world.plan.json in the current folder.\n\
     Docs: docs/reference/world-mcp.md\n"
        .to_string()
}

fn parse_plan_args(args: &[String]) -> (PathBuf, Vec<String>) {
    let mut path = PathBuf::from("world.plan.json");
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--plan" && i + 1 < args.len() {
            path = PathBuf::from(&args[i + 1]);
            i += 2;
            continue;
        }
        if let Some(value) = args[i].strip_prefix("--plan=") {
            path = PathBuf::from(value);
            i += 1;
            continue;
        }
        rest.push(args[i].clone());
        i += 1;
    }
    (path, rest)
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (path, args) = parse_plan_args(&raw);
    let command = args.first().map(String::as_str).unwrap_or("");
    let outcome = match command {
        "serve" => serve(&path).map_err(|err| err.to_string()),
        "tools" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&tools()).expect("the tools serialize")
            );
            Ok(())
        }
        "call" => {
            let Some(name) = args.get(1) else {
                eprintln!("{}", usage());
                std::process::exit(2);
            };
            let arguments = args.get(2).cloned().unwrap_or_else(|| "{}".to_string());
            let arguments: Value = match serde_json::from_str(&arguments) {
                Ok(value) => value,
                Err(err) => {
                    eprintln!("the tool arguments are not JSON: {err}");
                    std::process::exit(2);
                }
            };
            match run_tool(&path, name, &arguments) {
                Ok(value) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).expect("the result serializes")
                    );
                    Ok(())
                }
                Err(message) => Err(message),
            }
        }
        "help" | "--help" | "-h" => {
            print!("{}", usage());
            Ok(())
        }
        _ => {
            eprint!("{}", usage());
            std::process::exit(2);
        }
    };
    if let Err(message) = outcome {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan_path() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.json");
        (folder, path)
    }

    #[test]
    fn tools_edit_the_plan_and_save_it() {
        let (_folder, path) = plan_path();
        run_tool(
            &path,
            "fill_box",
            &json!({"from": [0, 64, 0], "to": [2, 64, 2], "block": "stone"}),
        )
        .unwrap();
        run_tool(
            &path,
            "set_block",
            &json!({"at": [0, 65, 0], "block": "oak_planks"}),
        )
        .unwrap();
        run_tool(
            &path,
            "add_rule",
            &json!({"name": "Welcome", "source": "if time.tick() < 10: panel.small(\"hi\", 2)"}),
        )
        .unwrap();
        let plan = Plan::load(&path).unwrap();
        assert_eq!(plan.boxes.len(), 1);
        assert_eq!(plan.blocks.len(), 1);
        assert_eq!(plan.rules.len(), 1);
        let summary = run_tool(&path, "plan_summary", &json!({})).unwrap();
        assert_eq!(summary["rules"][0]["id"], "welcome");
    }

    #[test]
    fn a_rule_that_does_not_parse_is_refused_and_nothing_is_added() {
        let (_folder, path) = plan_path();
        let error = run_tool(
            &path,
            "add_rule",
            &json!({"source": "if block.getid(0, 0, 0) = \"stone\": panel.small(\"x\")"}),
        )
        .unwrap_err();
        assert!(error.contains("Rasa error"), "{error}");
        assert!(Plan::load(&path).unwrap().rules.is_empty());
    }

    #[test]
    fn a_read_only_tool_does_not_create_a_plan() {
        let (_folder, path) = plan_path();
        run_tool(&path, "plan_summary", &json!({})).unwrap();
        assert!(!path.exists());
        run_tool(
            &path,
            "validate_rasa",
            &json!({"source": "if time.tick() < 1: panel.small(\"x\", 2)"}),
        )
        .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn marks_do_not_repeat_a_cell() {
        let (_folder, path) = plan_path();
        run_tool(
            &path,
            "mark_break",
            &json!({"from": [0, 0, 0], "to": [1, 0, 0]}),
        )
        .unwrap();
        let value = run_tool(
            &path,
            "mark_break",
            &json!({"from": [0, 0, 0], "to": [1, 0, 0]}),
        )
        .unwrap();
        assert_eq!(value["marked"], 0);
        assert_eq!(value["total"], 2);
    }
}
