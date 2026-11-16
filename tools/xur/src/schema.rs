//! The XUI class schema: every class, its base class and its properties in declaration order (a scene stores only which of them it sets,
//! as one bit mask per class of the hierarchy, so the order is what reads it). Loaded from XUIHelper's V8 XMLs in 17559.xhe's order.

use std::collections::HashMap;
use std::path::Path;

pub const LOAD_ORDER: [&str; 7] = [
    "XuiElements.xml",
    "XuiDataBinding.xml",
    "XamElements.xml",
    "17559CustomElements.xml",
    "17559SceneElements.xml",
    "17559ControlPackElements.xml",
    "17559HUDElements.xml",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Integer,
    Unsigned,
    Float,
    String,
    Colour,
    Vector,
    Quaternion,
    Object,
    Custom,
}

#[derive(Clone, Debug)]
pub struct PropDef {
    pub name: String,
    pub kind: Kind,
    pub indexed: bool,
}

#[derive(Clone, Debug)]
pub struct Class {
    pub base: Option<String>,
    pub props: Vec<PropDef>,
}

pub struct Schema {
    pub classes: HashMap<String, Class>,
}

impl Schema {
    pub fn load(dir: &Path) -> Result<Schema, String> {
        let class_re = regex::Regex::new(r#"(?s)<XUIClass\s+Name="([^"]+)"\s+BaseClassName="([^"]*)"[^>]*>(.*?)</XUIClass>"#).unwrap();
        let prop_re = regex::Regex::new(r#"(?s)<PropDef\b([^>]*?)(/>|>(.*?)</PropDef>)"#).unwrap();
        let attr = |s: &str, name: &str| {
            regex::Regex::new(&format!(r#"\b{name}="([^"]*)""#))
                .unwrap()
                .captures(s)
                .map(|c| c[1].to_string())
        };
        let mut classes = HashMap::new();
        for f in LOAD_ORDER {
            let text = std::fs::read_to_string(dir.join(f)).map_err(|e| format!("{}: {e}", dir.join(f).display()))?;
            for c in class_re.captures_iter(&text) {
                let name = c[1].to_string();
                let mut base = Some(c[2].to_string()).filter(|b| !b.is_empty() && b != "(null)");
                // XUIHelper has it under XuiNavButton; SettingsTabSignedIn.xur parses only this way (XB360_DASH README)
                if name == "AccountManagementNavButton" {
                    base = Some("GuideDashCommandNavButton".into());
                }
                let mut props = Vec::new();
                for p in prop_re.captures_iter(&c[3]) {
                    let a = &p[1];
                    let kind = match attr(a, "Type").as_deref() {
                        Some("bool") => Kind::Bool,
                        Some("integer") => Kind::Integer,
                        Some("unsigned") => Kind::Unsigned,
                        Some("float") => Kind::Float,
                        Some("string") => Kind::String,
                        Some("color") => Kind::Colour,
                        Some("vector") => Kind::Vector,
                        Some("quaternion") => Kind::Quaternion,
                        Some("object") => Kind::Object,
                        Some("custom") => Kind::Custom,
                        other => return Err(format!("{f}: {name}: unknown property type {other:?}")),
                    };
                    let flags = attr(a, "Flags").unwrap_or_default();
                    props.push(PropDef {
                        name: attr(a, "Name").unwrap_or_default(),
                        kind,
                        indexed: flags.split('|').any(|x| x == "indexed"),
                    });
                }
                if classes.insert(name.clone(), Class { base, props }).is_some() {
                    return Err(format!("{f}: class {name} declared twice"));
                }
            }
        }
        Ok(Schema { classes })
    }

    /// Root first, the class itself last; None when it or an ancestor is unknown.
    pub fn hierarchy(&self, name: &str) -> Option<Vec<&Class>> {
        let mut out = vec![self.classes.get(name)?];
        while let Some(b) = &out.last().unwrap().base {
            out.push(self.classes.get(b)?);
        }
        out.reverse();
        Some(out)
    }

    pub fn class(&self, name: &str) -> Option<&Class> {
        self.classes.get(name)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_schema_loads_and_knows_the_label() {
        let s = super::Schema::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schema")).unwrap();
        let h = s.hierarchy("XuiLabel").unwrap();
        assert_eq!(h[0].props[0].name, "Id", "the root is XuiElement");
        assert_eq!(
            h.last().unwrap().props[0].name,
            "MaxFlowLines",
            "XuiLabel adds one property to XuiControl"
        );
        assert!(
            h.iter().any(|c| c.props.iter().any(|p| p.name == "Text")),
            "a label's text comes from its hierarchy"
        );
        assert!(h.len() >= 3);
    }
}
