//! Emit one JSX component file per element (`guest-js/jsx/elements/<Name>.ts`) plus their
//! index, from the Rust IR: field docs from the schema (the doc comments of `src/models`),
//! own field types from [`super::IR_ELEMENTS`], and the per-element authoring rules in
//! [`JSX_ELEMENTS`] (children, bindable fields, which style fields apply). Each emitted
//! file is plain code: an explicit `<Name>Props`, a `<Name>Bindings` and a one-line
//! component (ADR 0009).

use serde_json::{Map, Value};

/// What an element takes between its tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsxChildren {
    /// Other elements (`children?: ElementChildren`).
    Elements,
    /// Text that fills this field; the field or the children, not both.
    Text(&'static str),
    /// Nothing.
    None,
}

/// Which shared style fields (`ElementStyle`) the element takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsxStyle {
    /// All of them, `bind` and `when` included.
    Full,
    /// Only `when`: the resolver expands `repeat` before it reads any other field of it.
    When,
    /// None (`spacer` has no style fields in the schema).
    None,
}

/// Authoring rules of one element.
pub struct JsxSpec {
    /// `type` on the wire.
    pub wire: &'static str,
    /// Component name.
    pub name: &'static str,
    pub children: JsxChildren,
    pub style: JsxStyle,
    /// Own fields `bind` may set (every style field may be bound too when `style` is
    /// `Full`). Each takes the field's own type as its value type.
    pub bind: &'static [&'static str],
}

/// Fields that are structure, never bound.
pub const STRUCTURAL_FIELDS: &[&str] = &[
    "type", "children", "bind", "when", "set", "each", "as", "limit", "template", "args",
];

use JsxChildren::{Elements, Text};
use JsxStyle::Full;

/// Per-element authoring rules. A test checks it against the schema: every element, and
/// every field of it either bindable, a style field, or structural.
pub const JSX_ELEMENTS: &[JsxSpec] = &[
    JsxSpec {
        wire: "vstack",
        name: "VStack",
        children: Elements,
        style: Full,
        bind: &["spacing", "alignment", "justify"],
    },
    JsxSpec {
        wire: "hstack",
        name: "HStack",
        children: Elements,
        style: Full,
        bind: &["spacing", "alignment", "justify"],
    },
    JsxSpec {
        wire: "zstack",
        name: "ZStack",
        children: Elements,
        style: Full,
        bind: &["alignment"],
    },
    JsxSpec {
        wire: "grid",
        name: "Grid",
        children: Elements,
        style: Full,
        bind: &["columns", "spacing", "rowSpacing"],
    },
    JsxSpec {
        wire: "container",
        name: "Container",
        children: Elements,
        style: Full,
        bind: &["contentAlignment"],
    },
    JsxSpec {
        wire: "text",
        name: "Text",
        children: Text("content"),
        style: Full,
        bind: &[
            "content",
            "fontSize",
            "fontWeight",
            "fontDesign",
            "textStyle",
            "color",
            "alignment",
            "lineLimit",
            "truncationMode",
            "minimumScaleFactor",
            "lineHeight",
            "letterSpacing",
            "underline",
            "strikethrough",
            "italic",
            "monospacedDigit",
        ],
    },
    JsxSpec {
        wire: "image",
        name: "Image",
        children: JsxChildren::None,
        style: Full,
        bind: &[
            "systemName",
            "asset",
            "data",
            "url",
            "size",
            "color",
            "contentMode",
            "fallbackSystemName",
            "symbolRendering",
            "symbolWeight",
            "paletteColors",
        ],
    },
    JsxSpec {
        wire: "progress",
        name: "Progress",
        children: JsxChildren::None,
        style: Full,
        bind: &[
            "value",
            "total",
            "label",
            "tint",
            "color",
            "barStyle",
            "startAt",
            "endAt",
            "trackColor",
            "thickness",
        ],
    },
    JsxSpec {
        wire: "gauge",
        name: "Gauge",
        children: JsxChildren::None,
        style: Full,
        bind: &[
            "value",
            "min",
            "max",
            "label",
            "currentValueLabel",
            "tint",
            "color",
            "gaugeStyle",
            "startAt",
            "endAt",
            "minLabel",
            "maxLabel",
        ],
    },
    JsxSpec {
        wire: "button",
        name: "Button",
        children: Text("label"),
        style: Full,
        bind: &[
            "label",
            "url",
            "action",
            "color",
            "backgroundColor",
            "fontSize",
            "textAlignment",
            "variant",
            "systemName",
            "disabled",
        ],
    },
    JsxSpec {
        wire: "toggle",
        name: "Toggle",
        children: JsxChildren::None,
        style: Full,
        bind: &[
            "isOn",
            "label",
            "tint",
            "action",
            "variant",
            "uncheckedTint",
        ],
    },
    JsxSpec {
        wire: "divider",
        name: "Divider",
        children: JsxChildren::None,
        style: Full,
        bind: &["color", "thickness"],
    },
    JsxSpec {
        wire: "date",
        name: "Date",
        children: JsxChildren::None,
        style: Full,
        bind: &["date", "dateStyle", "fontSize", "color"],
    },
    JsxSpec {
        wire: "chart",
        name: "Chart",
        children: JsxChildren::None,
        style: Full,
        bind: &[
            "chartType",
            "chartData",
            "tint",
            "showXAxis",
            "showYAxis",
            "showLegend",
            "yMin",
            "yMax",
            "interpolation",
            "innerRadius",
        ],
    },
    JsxSpec {
        wire: "list",
        name: "List",
        children: Elements,
        style: Full,
        bind: &["items", "spacing", "fontSize", "color"],
    },
    JsxSpec {
        wire: "link",
        name: "Link",
        children: Elements,
        style: Full,
        bind: &["url", "action"],
    },
    JsxSpec {
        wire: "shape",
        name: "Shape",
        children: JsxChildren::None,
        style: Full,
        bind: &["shapeType", "fill", "stroke", "strokeWidth", "size"],
    },
    JsxSpec {
        wire: "timer",
        name: "Timer",
        children: JsxChildren::None,
        style: Full,
        bind: &[
            "targetDate",
            "counting",
            "fontSize",
            "fontWeight",
            "color",
            "startDate",
            "showHours",
            "completedText",
        ],
    },
    JsxSpec {
        wire: "canvas",
        name: "Canvas",
        children: JsxChildren::None,
        style: Full,
        bind: &["width", "height", "elements"],
    },
    JsxSpec {
        wire: "label",
        name: "Label",
        children: Text("text"),
        style: Full,
        bind: &[
            "text",
            "systemName",
            "iconColor",
            "fontSize",
            "fontWeight",
            "color",
            "spacing",
        ],
    },
    JsxSpec {
        wire: "repeat",
        name: "Repeat",
        children: JsxChildren::None,
        style: JsxStyle::When,
        bind: &[],
    },
    JsxSpec {
        wire: "use",
        name: "Use",
        children: JsxChildren::None,
        style: Full,
        bind: &[],
    },
    JsxSpec {
        wire: "spacer",
        name: "Spacer",
        children: JsxChildren::None,
        style: JsxStyle::None,
        bind: &[],
    },
];

/// Spacer is not in `IR_ELEMENTS` (it has no style fields).
const SPACER_FIELDS: &[&str] = &["minLength?: number"];

const HEADER: &str =
    "// AUTO-GENERATED by `cargo run --bin gen-ts --features codegen` from `src/models`\n\
// (field docs) and `src/codegen/jsx.rs` (children, bindable fields). Do not edit.\n";

/// TS type names the element files import from `generated/widget-types`.
fn type_names(ty: &str) -> impl Iterator<Item = &str> {
    ty.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.starts_with(|c: char| c.is_ascii_uppercase()) && *w != "Record")
}

fn jsdoc(out: &mut String, indent: &str, text: &str) {
    let text = text.replace("*/", "*\\/");
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() == 1 {
        out.push_str(&format!("{indent}/** {} */\n", lines[0]));
        return;
    }
    out.push_str(&format!("{indent}/**\n"));
    for l in lines {
        if l.is_empty() {
            out.push_str(&format!("{indent} *\n"));
        } else {
            out.push_str(&format!("{indent} * {l}\n"));
        }
    }
    out.push_str(&format!("{indent} */\n"));
}

/// `name?: type` → (name, optional, type).
fn split_field(f: &str) -> (&str, bool, &str) {
    let (name, ty) = f.split_once(':').expect("`name: type`");
    let ty = ty.trim();
    match name.strip_suffix('?') {
        Some(n) => (n, true, ty),
        None => (name, false, ty),
    }
}

fn schema_variants() -> (Value, Vec<Value>) {
    let schema = serde_json::to_value(schemars::schema_for!(crate::models::WidgetConfig))
        .expect("schema serializes");
    let variants = schema["definitions"]["WidgetElement"]["oneOf"]
        .as_array()
        .expect("oneOf")
        .clone();
    (schema, variants)
}

fn variant<'a>(variants: &'a [Value], wire: &str) -> &'a Map<String, Value> {
    variants
        .iter()
        .find(|v| v["properties"]["type"]["enum"][0] == wire)
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("no schema variant `{wire}`"))
}

fn own_fields(spec: &JsxSpec) -> (&'static str, &'static [&'static str]) {
    if spec.wire == "spacer" {
        return ("SpacerElement", SPACER_FIELDS);
    }
    let ir = super::IR_ELEMENTS
        .iter()
        .find(|e| e.wire == spec.wire)
        .unwrap_or_else(|| panic!("`{}` missing in IR_ELEMENTS", spec.wire));
    (ir.ts_name, ir.fields)
}

fn emit_element(spec: &JsxSpec, variants: &[Value]) -> String {
    let v = variant(variants, spec.wire);
    let props = v["properties"].as_object().expect("properties");
    let doc = |name: &str| {
        props
            .get(name)
            .and_then(|p| p["description"].as_str())
            .unwrap_or_default()
            .to_string()
    };
    let (element_ts, own) = own_fields(spec);
    let own: Vec<(&str, bool, &str)> = own.iter().map(|f| split_field(f)).collect();
    let own_names: Vec<&str> = own.iter().map(|f| f.0).collect();
    let mut style: Vec<&str> = props
        .keys()
        .map(String::as_str)
        .filter(|k| !own_names.contains(k) && !["type", "bind", "when"].contains(k))
        .collect();
    if spec.style != JsxStyle::Full {
        style.clear();
    }
    let text_field = match spec.children {
        Text(f) => Some(f),
        _ => None,
    };
    let name = spec.name;
    let ctx = if spec.style == JsxStyle::None {
        ""
    } else {
        "<C extends Context = any>"
    };

    // Imports.
    let mut generated: Vec<&str> = vec![element_ts];
    for (field, _, ty) in &own {
        if *field != "children" && *field != "set" {
            generated.extend(type_names(ty));
        }
    }
    if !style.is_empty() {
        generated.push("ElementStyle");
    }
    generated.sort_unstable();
    generated.dedup();
    let mut core: Vec<&str> = Vec::new();
    if spec.style != JsxStyle::None {
        core.push("Context");
        core.push("When");
    }
    if spec.style == JsxStyle::Full {
        core.extend(["Bind", "StyleBindings"]);
    }
    if own_names.contains(&"set") {
        core.push("SetProp");
    }
    match spec.children {
        Elements => core.push("ElementChildren"),
        Text(_) => core.push("TextChild"),
        JsxChildren::None => {}
    }
    core.sort_unstable();

    let mut out = String::from(HEADER);
    out.push('\n');
    out.push_str(&format!(
        "import type {{ {} }} from \"../../generated/widget-types\";\n",
        generated.join(", ")
    ));
    if !core.is_empty() {
        out.push_str(&format!(
            "import type {{ {} }} from \"../types\";\n",
            core.join(", ")
        ));
    }
    out.push_str("import { element } from \"../element\";\n\n");

    // Bindings.
    if spec.style == JsxStyle::Full {
        jsdoc(
            &mut out,
            "",
            &format!(
                "Fields of `<{name}>` that `bind` may set, each with the value type it takes."
            ),
        );
        out.push_str(&format!(
            "export interface {name}Bindings extends StyleBindings {{\n"
        ));
        for b in spec.bind {
            let (_, _, ty) = own
                .iter()
                .find(|f| f.0 == *b)
                .unwrap_or_else(|| panic!("`{}.{b}` is not a field", spec.wire));
            out.push_str(&format!("  {b}: {ty};\n"));
        }
        out.push_str("}\n\n");
    }

    // Props.
    let element_doc = v
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let props_name = if text_field.is_some() {
        format!("{name}Fields")
    } else {
        format!("{name}Props")
    };
    let props_doc = match text_field {
        Some(f) => {
            format!("Props of `<{name}>` but its text (`{f}` or the children): {element_doc}")
        }
        None => format!(
            "Props of `<{name}>` (`{{\"type\": \"{}\"}}`): {element_doc}",
            spec.wire
        ),
    };
    jsdoc(&mut out, "", &props_doc);
    out.push_str(&format!("export interface {props_name}{ctx} {{\n"));
    for (field, optional, ty) in &own {
        if Some(*field) == text_field {
            continue;
        }
        let q = if *optional { "?" } else { "" };
        let ty = match *field {
            "children" => "ElementChildren".to_string(),
            "set" => "SetProp<C>".to_string(),
            _ => ty.to_string(),
        };
        jsdoc(&mut out, "  ", &doc(field));
        out.push_str(&format!("  {field}{q}: {ty};\n"));
    }
    for field in &style {
        jsdoc(&mut out, "  ", &doc(field));
        out.push_str(&format!("  {field}?: ElementStyle[\"{field}\"];\n"));
    }
    if spec.style == JsxStyle::Full {
        jsdoc(&mut out, "  ", &doc("bind"));
        out.push_str(&format!("  bind?: Bind<C, {name}Bindings>;\n"));
    }
    if spec.style != JsxStyle::None {
        jsdoc(&mut out, "  ", &doc("when"));
        out.push_str("  when?: When<C>;\n");
    }
    out.push_str("}\n\n");

    if let Some(f) = text_field {
        let (_, _, ty) = own.iter().find(|x| x.0 == f).expect("text field");
        jsdoc(&mut out, "", &format!("Props of `<{name}>` (`{{\"type\": \"{}\"}}`): {element_doc}\nThe text is `{f}` or the children, not both.", spec.wire));
        out.push_str(&format!(
            "export type {name}Props<C extends Context = any> = {name}Fields<C> &\n"
        ));
        out.push_str("  (\n");
        out.push_str("    | {\n");
        jsdoc(&mut out, "        ", &doc(f));
        out.push_str(&format!(
            "        {f}: {ty};\n        children?: undefined;\n      }}\n"
        ));
        out.push_str(&format!("    | {{\n        {f}?: undefined;\n"));
        jsdoc(
            &mut out,
            "        ",
            &format!("The text (`{f}`): strings, numbers, handles (`{{{{path}}}}`)."),
        );
        out.push_str("        children: TextChild;\n      }\n  );\n\n");
    }

    // Component.
    let rule = match spec.children {
        Elements => ", \"elements\"".to_string(),
        Text(f) => format!(", {{ text: \"{f}\" }}"),
        JsxChildren::None => String::new(),
    };
    jsdoc(&mut out, "", element_doc);
    out.push_str(&format!(
        "export function {name}(props: {name}Props): {element_ts} {{\n"
    ));
    out.push_str(&format!(
        "  return element(\"{}\", props{rule}) as {element_ts};\n}}\n",
        spec.wire
    ));
    out.push_str(&format!(
        "{name}.elementType = \"{}\" as const;\n",
        spec.wire
    ));
    out
}

fn emit_index() -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    out.push_str("import type { Context } from \"../types\";\n");
    let mut el_types: Vec<&str> = JSX_ELEMENTS.iter().map(|s| own_fields(s).0).collect();
    el_types.sort_unstable();
    out.push_str(&format!(
        "import type {{ {} }} from \"../../generated/widget-types\";\n",
        el_types.join(", ")
    ));
    for s in JSX_ELEMENTS {
        let n = s.name;
        out.push_str(&format!("import type {{ {n}Props }} from \"./{n}\";\n"));
    }
    out.push('\n');
    for s in JSX_ELEMENTS {
        let n = s.name;
        let mut names = vec![n.to_string(), format!("type {n}Props")];
        if s.style == JsxStyle::Full {
            names.push(format!("type {n}Bindings"));
        }
        if matches!(s.children, Text(_)) {
            names.push(format!("type {n}Fields"));
        }
        out.push_str(&format!(
            "export {{ {} }} from \"./{n}\";\n",
            names.join(", ")
        ));
    }
    out.push('\n');
    jsdoc(
        &mut out,
        "",
        "Every element component with its props typed against context `C`.",
    );
    out.push_str("export interface ElementComponents<C extends Context> {\n");
    for s in JSX_ELEMENTS {
        let n = s.name;
        let props = if s.style == JsxStyle::None {
            format!("{n}Props")
        } else {
            format!("{n}Props<C>")
        };
        out.push_str(&format!(
            "  {n}: (props: {props}) => {};\n",
            own_fields(s).0
        ));
    }
    out.push_str("}\n");
    out
}

/// `(file name, contents)` of every element file and `index.ts`.
pub fn emit_jsx_elements() -> Vec<(String, String)> {
    let (_schema, variants) = schema_variants();
    let mut files: Vec<(String, String)> = JSX_ELEMENTS
        .iter()
        .map(|s| (format!("{}.ts", s.name), emit_element(s, &variants)))
        .collect();
    files.push(("index.ts".into(), emit_index()));
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::ELEMENT_TYPES;

    /// The authoring table covers every element, and every schema field of each is
    /// bindable, a style field (when the element takes them), or structural.
    #[test]
    fn jsx_table_is_exhaustive_against_the_schema() {
        let wires: Vec<&str> = JSX_ELEMENTS.iter().map(|s| s.wire).collect();
        let mut want: Vec<&str> = ELEMENT_TYPES.to_vec();
        let mut got = wires.clone();
        want.sort_unstable();
        got.sort_unstable();
        assert_eq!(got, want);

        let (_schema, variants) = schema_variants();
        let style: Vec<String> = variant(&variants, "vstack")["properties"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| {
                ![
                    "type",
                    "children",
                    "spacing",
                    "alignment",
                    "justify",
                    "bind",
                    "when",
                ]
                .contains(&k.as_str())
            })
            .cloned()
            .collect();
        for spec in JSX_ELEMENTS {
            let props = variant(&variants, spec.wire)["properties"]
                .as_object()
                .unwrap();
            for b in spec.bind {
                assert!(
                    props.contains_key(*b),
                    "`{}.{b}` is bindable but not in the schema",
                    spec.wire
                );
                assert!(
                    !STRUCTURAL_FIELDS.contains(b) && !style.contains(&b.to_string()),
                    "`{}.{b}`",
                    spec.wire
                );
            }
            // Without `bind` in the schema (spacer) nothing is bindable.
            let bindable = props.contains_key("bind");
            assert!(
                bindable || (spec.style == JsxStyle::None && spec.bind.is_empty()),
                "`{}`: no `bind` in the schema",
                spec.wire
            );
            for field in props.keys().filter(|_| bindable) {
                let ok = spec.bind.contains(&field.as_str())
                    || STRUCTURAL_FIELDS.contains(&field.as_str())
                    || style.contains(field);
                assert!(
                    ok,
                    "`{}.{field}`: neither bindable, style nor structural",
                    spec.wire
                );
            }
            if let Text(f) = spec.children {
                assert!(
                    spec.bind.contains(&f),
                    "`{}`: the text field is bindable",
                    spec.wire
                );
            }
            let has_children = props.contains_key("children");
            assert_eq!(
                has_children,
                spec.children == Elements,
                "`{}.children`",
                spec.wire
            );
        }
    }

    #[test]
    fn jsx_element_files_are_generated_and_current() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("guest-js/jsx/elements");
        let files = emit_jsx_elements();
        for (name, body) in &files {
            let disk = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
            assert!(
                disk == *body,
                "guest-js/jsx/elements/{name} is stale: run `pnpm codegen`"
            );
        }
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .map(|d| {
                d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        on_disk.sort();
        let mut emitted: Vec<String> = files.into_iter().map(|(n, _)| n).collect();
        emitted.sort();
        assert_eq!(on_disk, emitted, "extra files in guest-js/jsx/elements");
    }
}
