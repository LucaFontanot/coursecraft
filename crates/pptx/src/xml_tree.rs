//! Lightweight XML tree parsing and attribute helpers for PPTX import.

use crate::PptxError;

/// Returns the local name of an XML tag or attribute, stripping any prefix.
pub(crate) fn local_name(tag: &str) -> &str {
    if let Some((_, local)) = tag.split_once(':') {
        local
    } else {
        tag
    }
}

/// A lightweight parsed XML node.
#[derive(Debug, Clone)]
pub(crate) struct XmlNode {
    pub(crate) name: String,
    pub(crate) attributes: Vec<(String, String)>,
    pub(crate) text: String,
    pub(crate) children: Vec<XmlNode>,
}

impl XmlNode {
    pub(crate) fn attr(&self, key: &str) -> Option<&str> {
        for (k, v) in &self.attributes {
            if k == key {
                return Some(v.as_str());
            }
        }
        let target_local = local_name(key);
        for (k, v) in &self.attributes {
            if local_name(k) == target_local {
                return Some(v.as_str());
            }
        }
        None
    }

    pub(crate) fn child(&self, name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.name == name)
    }

    pub(crate) fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.name == name)
    }

    pub(crate) fn find_descendant(&self, name: &str) -> Option<&XmlNode> {
        if self.name == name {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find_descendant(name) {
                return Some(found);
            }
        }
        None
    }
}

/// Parse an XML string into an [`XmlNode`] tree, enforcing `max_depth`.
pub(crate) fn parse_xml_tree(
    xml_str: &str,
    part_name: &str,
    max_depth: usize,
) -> Result<XmlNode, PptxError> {
    let mut reader = quick_xml::reader::Reader::from_str(xml_str);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(e)) => {
                if stack.len().saturating_add(1) > max_depth {
                    return Err(PptxError::XmlDepthExceeded(part_name.to_string()));
                }
                let node = make_xml_node(&e, &reader, part_name)?;
                stack.push(node);
            }
            Ok(quick_xml::events::Event::Empty(e)) => {
                if stack.len().saturating_add(1) > max_depth {
                    return Err(PptxError::XmlDepthExceeded(part_name.to_string()));
                }
                let node = make_xml_node(&e, &reader, part_name)?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else if root.is_none() {
                    root = Some(node);
                }
            }
            Ok(quick_xml::events::Event::End(_)) => {
                let Some(node) = stack.pop() else {
                    return Err(PptxError::MalformedXml {
                        part: part_name.to_string(),
                        message: "Unexpected closing tag".to_string(),
                    });
                };
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else {
                    root = Some(node);
                }
            }
            Ok(quick_xml::events::Event::Text(t)) => {
                if let Some(parent) = stack.last_mut() {
                    let decoded = t.decode().map_err(|e| PptxError::MalformedXml {
                        part: part_name.to_string(),
                        message: e.to_string(),
                    })?;
                    let unescaped = quick_xml::escape::unescape(&decoded).map_err(|e| {
                        PptxError::MalformedXml {
                            part: part_name.to_string(),
                            message: e.to_string(),
                        }
                    })?;
                    parent.text.push_str(&unescaped);
                }
            }
            Ok(quick_xml::events::Event::GeneralRef(reference)) => {
                if let Some(parent) = stack.last_mut() {
                    if let Some(c) =
                        reference
                            .resolve_char_ref()
                            .map_err(|e| PptxError::MalformedXml {
                                part: part_name.to_string(),
                                message: e.to_string(),
                            })?
                    {
                        parent.text.push(c);
                    } else {
                        let name = reference.decode().map_err(|e| PptxError::MalformedXml {
                            part: part_name.to_string(),
                            message: e.to_string(),
                        })?;
                        let ch = match name.as_ref() {
                            "lt" => '<',
                            "gt" => '>',
                            "amp" => '&',
                            "apos" => '\'',
                            "quot" => '"',
                            other => {
                                return Err(PptxError::MalformedXml {
                                    part: part_name.to_string(),
                                    message: format!("unknown entity &{other};"),
                                });
                            }
                        };
                        parent.text.push(ch);
                    }
                }
            }
            Ok(quick_xml::events::Event::CData(cdata)) => {
                if let Some(parent) = stack.last_mut() {
                    let decoded = cdata.decode().map_err(|e| PptxError::MalformedXml {
                        part: part_name.to_string(),
                        message: e.to_string(),
                    })?;
                    parent.text.push_str(&decoded);
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Err(e) => {
                return Err(PptxError::MalformedXml {
                    part: part_name.to_string(),
                    message: e.to_string(),
                });
            }
            _ => {}
        }
    }

    root.ok_or_else(|| PptxError::MalformedXml {
        part: part_name.to_string(),
        message: "Empty XML document".to_string(),
    })
}

fn make_xml_node<B: std::io::BufRead>(
    e: &quick_xml::events::BytesStart<'_>,
    reader: &quick_xml::reader::Reader<B>,
    part_name: &str,
) -> Result<XmlNode, PptxError> {
    let name_str =
        std::str::from_utf8(e.name().into_inner()).map_err(|e| PptxError::MalformedXml {
            part: part_name.to_string(),
            message: e.to_string(),
        })?;
    let local = local_name(name_str).to_string();
    let mut attributes = Vec::new();
    for attr_res in e.attributes() {
        let attr = attr_res.map_err(|e| PptxError::MalformedXml {
            part: part_name.to_string(),
            message: e.to_string(),
        })?;
        let key =
            std::str::from_utf8(attr.key.into_inner()).map_err(|e| PptxError::MalformedXml {
                part: part_name.to_string(),
                message: e.to_string(),
            })?;
        let val = attr
            .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, reader.decoder())
            .map_err(|e| PptxError::MalformedXml {
                part: part_name.to_string(),
                message: e.to_string(),
            })?;
        attributes.push((key.to_string(), val.into_owned()));
    }
    Ok(XmlNode {
        name: local,
        attributes,
        text: String::new(),
        children: Vec::new(),
    })
}

pub(crate) fn attr_f64(node: &XmlNode, name: &str) -> Option<f64> {
    node.attr(name)
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
}

pub(crate) fn attr_span(node: &XmlNode, name: &str) -> usize {
    node.attr(name)
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0 && *value <= 50)
        .unwrap_or(1)
}

pub(crate) fn attr_flag(node: &XmlNode, name: &str) -> bool {
    node.attr(name)
        .is_some_and(|value| value == "1" || value == "true")
}

/// Parse an EMU coordinate, rejecting non-numeric, negative, or absurdly huge values.
pub(crate) fn parse_emu(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    let val: i64 = trimmed.parse().ok()?;
    if !(0..=100_000_000_000).contains(&val) {
        return None;
    }
    Some(val as f64)
}

/// Parse an EMU position. Unlike a size it may be negative: a shape can sit partly
/// off the slide. Non-numeric or absurdly huge values are still rejected.
pub(crate) fn parse_emu_offset(s: &str) -> Option<f64> {
    let val: i64 = s.trim().parse().ok()?;
    if !(-100_000_000_000..=100_000_000_000).contains(&val) {
        return None;
    }
    Some(val as f64)
}
