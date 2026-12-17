// shop_data.bin (ps2data/image/ff12/test_battle/in/binaryfile/): every shop's stock as a tree of nodes.
// Layout (decoded 2026-12-17, see analysis/player-modkit-plan.md "Shop data"):
//   node header, 12 bytes: u16 kind (low byte 0x64, high byte 0 = map, 1 = switch, 2 = list), u16 0,
//   u16 element size, u16 count, u32 absolute offset of the elements.
//   map    (elem 8):  u32 key, u32 node offset    (the root: shop id -> stock node)
//   switch (elem 8):  u16 condition, u16 value, u32 node offset (first matching child wins; condition 0 = else)
//   list   (elem 2):  u16 item ids, padded to 4 bytes
// The original file is laid out depth first, each element block right after its header; `build` writes the same
// order, so an unchanged tree rebuilds byte for byte.
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Map(Vec<(u32, Node)>),
    Switch(Vec<(u16, u16, Node)>),
    List(Vec<u16>),
}

fn u16at(d: &[u8], o: usize) -> Result<u16, String> {
    d.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| format!("shop data: read past the end at {o:#x}"))
}
fn u32at(d: &[u8], o: usize) -> Result<u32, String> {
    d.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| format!("shop data: read past the end at {o:#x}"))
}

pub fn parse(d: &[u8]) -> Result<Node, String> {
    node(d, 0, 0)
}

fn node(d: &[u8], at: usize, depth: usize) -> Result<Node, String> {
    if depth > 16 {
        return Err("shop data: nesting too deep".into());
    }
    let kind = u16at(d, at)?;
    let (elem, count, ptr) = (u16at(d, at + 4)? as usize, u16at(d, at + 6)? as usize, u32at(d, at + 8)? as usize);
    if kind & 0xFF != 0x64 {
        return Err(format!("shop data: node at {at:#x} has kind {kind:#x}"));
    }
    match kind >> 8 {
        0 | 1 if elem == 8 => {
            let mut m = vec![];
            let mut s = vec![];
            for i in 0..count {
                let e = ptr + 8 * i;
                let child = node(d, u32at(d, e + 4)? as usize, depth + 1)?;
                if kind >> 8 == 0 {
                    m.push((u32at(d, e)?, child));
                } else {
                    s.push((u16at(d, e)?, u16at(d, e + 2)?, child));
                }
            }
            Ok(if kind >> 8 == 0 { Node::Map(m) } else { Node::Switch(s) })
        }
        2 if elem == 2 => Ok(Node::List((0..count).map(|i| u16at(d, ptr + 2 * i)).collect::<Result<_, _>>()?)),
        k => Err(format!("shop data: node at {at:#x}: kind {k} with element size {elem}")),
    }
}

pub fn build(n: &Node) -> Vec<u8> {
    let mut out = vec![];
    emit(n, &mut out);
    out
}

fn emit(n: &Node, out: &mut Vec<u8>) {
    let at = out.len();
    let (kind, elem, count) = match n {
        Node::Map(v) => (0x0064u16, 8u16, v.len()),
        Node::Switch(v) => (0x0164, 8, v.len()),
        Node::List(v) => (0x0264, 2, v.len()),
    };
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&elem.to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
    let ptr = (at + 12) as u32;
    out.extend_from_slice(&if count == 0 && matches!(n, Node::List(_)) { ptr } else { ptr }.to_le_bytes());
    match n {
        Node::List(v) => {
            for x in v {
                out.extend_from_slice(&x.to_le_bytes());
            }
            while out.len() % 4 != 0 {
                out.push(0);
            }
        }
        Node::Map(_) | Node::Switch(_) => {
            let table = out.len();
            out.resize(table + 8 * count, 0);
            let kids: Vec<(&Node, [u8; 4])> = match n {
                Node::Map(v) => v.iter().map(|(k, c)| (c, k.to_le_bytes())).collect(),
                Node::Switch(v) => v
                    .iter()
                    .map(|(c, x, ch)| {
                        let mut b = [0u8; 4];
                        b[..2].copy_from_slice(&c.to_le_bytes());
                        b[2..].copy_from_slice(&x.to_le_bytes());
                        (ch, b)
                    })
                    .collect(),
                Node::List(_) => unreachable!(),
            };
            for (i, (child, key)) in kids.into_iter().enumerate() {
                let e = table + 8 * i;
                out[e..e + 4].copy_from_slice(&key);
                let cat = out.len() as u32;
                out[e + 4..e + 8].copy_from_slice(&cat.to_le_bytes());
                emit(child, out);
            }
        }
    }
}

/// A stock list inside a shop, addressed by its path of switch-branch indices ("" for a shop that is one list).
#[derive(Clone, Debug)]
pub struct Stock {
    pub path: String,
    /// Conditions on the way down: (condition, value) of each switch branch taken.
    pub when: Vec<(u16, u16)>,
    pub items: Vec<u16>,
}

pub fn stocks(n: &Node) -> Vec<Stock> {
    let mut v = vec![];
    walk(n, String::new(), vec![], &mut v);
    v
}

fn walk(n: &Node, path: String, when: Vec<(u16, u16)>, out: &mut Vec<Stock>) {
    match n {
        Node::List(items) => out.push(Stock { path, when, items: items.clone() }),
        Node::Switch(kids) => {
            for (i, (c, x, ch)) in kids.iter().enumerate() {
                let mut w = when.clone();
                w.push((*c, *x));
                walk(ch, if path.is_empty() { i.to_string() } else { format!("{path}.{i}") }, w, out);
            }
        }
        Node::Map(kids) => {
            for (k, ch) in kids {
                let _ = k;
                walk(ch, path.clone(), when.clone(), out);
            }
        }
    }
}

/// The node of shop index `shop` (position in the root map).
pub fn shop_mut(root: &mut Node, shop: usize) -> Result<&mut Node, String> {
    match root {
        Node::Map(v) => {
            let n = v.len();
            v.get_mut(shop).map(|(_, c)| c).ok_or_else(|| format!("no shop {shop} (0-{})", n.saturating_sub(1)))
        }
        _ => Err("shop data root is not a map".into()),
    }
}

pub fn list_mut<'a>(n: &'a mut Node, path: &str) -> Result<&'a mut Vec<u16>, String> {
    let mut cur = n;
    if !path.is_empty() {
        for part in path.split('.') {
            let i: usize = part.parse().map_err(|_| format!("bad stock path '{path}'"))?;
            cur = match cur {
                Node::Switch(v) => &mut v.get_mut(i).ok_or_else(|| format!("stock path '{path}': no branch {i}"))?.2,
                _ => return Err(format!("stock path '{path}' goes past a list")),
            };
        }
    }
    match cur {
        Node::List(v) => Ok(v),
        Node::Switch(v) => Err(format!("stock path '{path}' names a switch with {} branches; add .<branch>", v.len())),
        Node::Map(_) => Err("stock path names the root".into()),
    }
}

pub fn cond_text(c: u16, x: u16) -> String {
    match c {
        0 => "otherwise".into(),
        2 => format!("story >= {x}"),
        _ => format!("condition {c} value {x}"),
    }
}

pub fn shops_json(root: &Node, name: &dyn Fn(u16) -> String) -> Value {
    let Node::Map(v) = root else { return json!([]) };
    Value::Array(
        v.iter()
            .enumerate()
            .map(|(i, (key, n))| {
                let st: Vec<Value> = stocks(n)
                    .into_iter()
                    .map(|s| {
                        json!({
                            "path": s.path,
                            "when": s.when.iter().map(|(c, x)| cond_text(*c, *x)).collect::<Vec<_>>(),
                            "items": s.items.iter().map(|&id| json!({"id": format!("{id:04X}"), "name": name(id)})).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                json!({"shop": i, "key": key, "stocks": st})
            })
            .collect(),
    )
}
