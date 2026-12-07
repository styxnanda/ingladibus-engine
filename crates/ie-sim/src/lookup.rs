//! Derived tables that turn the content's interned words into indices. Rebuilt from the
//! content on every load, never saved.

use ie_content::ContentDb;
use ie_expr::{Op, Program, Root};

/// Word-to-index maps and static facts about programs.
#[derive(Clone, Debug)]
pub struct Lookup {
    /// Per symbol: need index.
    pub need: Vec<Option<u16>>,
    /// Per symbol: role index.
    pub role: Vec<Option<u16>>,
    /// Per symbol: place index.
    pub place: Vec<Option<u16>>,
    /// Per symbol: goal index.
    pub goal: Vec<Option<u16>>,
    /// Per symbol: trait index.
    pub trait_: Vec<Option<u16>>,
    /// Per symbol: storylet index.
    pub storylet: Vec<Option<u16>>,
    /// Per symbol: pack-defined cause index.
    pub cause: Vec<Option<u16>>,
    /// Symbol of each stage, by `StageId`.
    pub stage_sym: Vec<u32>,
    /// Symbol for female and male.
    pub sex_sym: [u32; 2],
    /// Symbols of the four seasons.
    pub season_sym: [u32; 4],
    /// Symbol of each role, by index.
    pub role_sym: Vec<u32>,
    /// Index of the hunger need, if the pack has one.
    pub need_hunger: Option<u16>,
    /// Per action: index of the first consideration that reads `target`.
    pub first_target_cons: Vec<usize>,
}

fn local(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

fn uses_target(p: &Program) -> bool {
    p.ops.iter().any(|o| matches!(o, Op::Root(Root::Target)))
}

impl Lookup {
    /// Build the tables for a content database.
    #[must_use]
    pub fn new(c: &ContentDb) -> Lookup {
        let n = c.symbols.len();
        let map = |ids: &mut dyn Iterator<Item = String>| -> Vec<Option<u16>> {
            let mut v = vec![None; n];
            for (i, id) in ids.enumerate() {
                if let Some(s) = c.symbols.get(&id)
                    && let Some(slot) = v.get_mut(usize::try_from(s).unwrap_or(usize::MAX))
                {
                    *slot = u16::try_from(i).ok();
                }
            }
            v
        };
        let need = map(&mut c.needs.iter().map(|x| local(&x.id).to_owned()));
        let role = map(&mut c.roles.iter().map(|x| local(&x.id).to_owned()));
        let place = map(&mut c.locations.iter().map(|x| local(&x.id).to_owned()));
        let goal = map(&mut c.goals.iter().map(|x| local(&x.id).to_owned()));
        let trait_ = map(&mut c.traits.iter().map(|x| local(&x.id).to_owned()));
        let storylet = map(&mut c.storylets.iter().map(|x| local(&x.id).to_owned()));
        let cause = map(&mut c.causes.iter().cloned());
        let sym = |w: &str| c.symbols.get(w).unwrap_or(u32::MAX);
        let stage_sym = c.stages.iter().map(|s| sym(local(&s.id))).collect();
        let role_sym = c.roles.iter().map(|r| sym(local(&r.id))).collect();
        let cons_uses_target: Vec<Vec<bool>> = c
            .actions
            .iter()
            .map(|a| {
                a.considerations
                    .iter()
                    .map(|k| uses_target(&k.input))
                    .collect()
            })
            .collect();
        let first_target_cons = cons_uses_target
            .iter()
            .map(|v| v.iter().position(|b| *b).unwrap_or(v.len()))
            .collect();
        Lookup {
            need,
            role,
            place,
            goal,
            trait_,
            storylet,
            cause,
            stage_sym,
            sex_sym: [sym("female"), sym("male")],
            season_sym: [sym("spring"), sym("summer"), sym("autumn"), sym("winter")],
            role_sym,
            need_hunger: c
                .needs
                .iter()
                .position(|x| local(&x.id) == "hunger")
                .and_then(|i| u16::try_from(i).ok()),
            first_target_cons,
        }
    }

    /// Index of a symbol in one of the per-symbol tables.
    #[must_use]
    pub fn get(table: &[Option<u16>], sym: u32) -> Option<u16> {
        table.get(usize::try_from(sym).ok()?).copied().flatten()
    }
}
