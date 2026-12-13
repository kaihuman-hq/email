//! Stack grouping (moved from `web/templates.rs`; used by the HTML lists and the mobile API).

/// Input for [`group`]: what the stacking rules need to know about one row.
#[derive(Debug, Clone)]
pub struct Cand {
    /// The thread's stack key (`group.key`).
    pub key: Option<String>,
    pub needs: bool,
    pub ts: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Slot {
    One(usize),
    /// Group key and member indices: needs-attention first, then newest first.
    Stack(String, Vec<usize>),
}

/// Stacks rows by key (two or more); a stack sits at its newest member.
pub fn group(c: &[Cand]) -> Vec<Slot> {
    use std::collections::HashMap;
    let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, x) in c.iter().enumerate() {
        if let Some(k) = &x.key {
            by_key.entry(k).or_default().push(i);
        }
    }
    let mut out = Vec::new();
    let mut done: Vec<bool> = vec![false; c.len()];
    for i in 0..c.len() {
        if done[i] {
            continue;
        }
        let Some(k) = c[i].key.as_deref() else {
            out.push(Slot::One(i));
            continue;
        };
        let members = &by_key[k];
        if members.len() < 2 {
            out.push(Slot::One(i));
            continue;
        }
        let newest = members
            .iter()
            .copied()
            .min_by_key(|&j| (std::cmp::Reverse(c[j].ts), j))
            .unwrap_or(i);
        if newest != i {
            continue; // emitted at its newest member's position
        }
        let mut ms = members.clone();
        ms.sort_by_key(|&j| (!c[j].needs, std::cmp::Reverse(c[j].ts), j));
        for &j in &ms {
            done[j] = true;
        }
        out.push(Slot::Stack(k.to_string(), ms));
    }
    out
}
