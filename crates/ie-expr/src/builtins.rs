//! The builtin table: every member the language knows, with its type signature. Adding a
//! builtin is one line here plus its implementation in `ie-sim` (docs/08 §3).

/// Static types of the language.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Kind {
    /// Boolean.
    Bool,
    /// Fixed-point number (x1000).
    Num,
    /// A symbol: an id, tag or other word.
    Sym,
    /// A person.
    Person,
    /// A directed relationship `a -> b`.
    Rel,
    /// A household.
    Household,
    /// A place (settlement).
    Place,
    /// The world.
    World,
    /// A list of persons.
    PersonList,
    /// No value (statements).
    Void,
    /// Global functions have no receiver.
    Global,
}

impl Kind {
    /// Name for error messages.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Bool => "bool",
            Kind::Num => "num",
            Kind::Sym => "symbol",
            Kind::Person => "person",
            Kind::Rel => "relationship",
            Kind::Household => "household",
            Kind::Place => "place",
            Kind::World => "world",
            Kind::PersonList => "list of persons",
            Kind::Void => "nothing",
            Kind::Global => "global",
        }
    }
}

/// One member of the language.
#[derive(Copy, Clone, Debug)]
pub struct Builtin {
    /// Type it is called on.
    pub recv: Kind,
    /// Name.
    pub name: &'static str,
    /// Argument types.
    pub args: &'static [Kind],
    /// Result type.
    pub ret: Kind,
    /// May appear on the left of `=`, `+=`, `-=`.
    pub settable: bool,
    /// One-line description for `ie docs builtins`.
    pub doc: &'static str,
}

use Kind::{Bool, Global, Household, Num, Person, PersonList, Place, Rel, Sym, Void, World};

const fn b(
    recv: Kind,
    name: &'static str,
    args: &'static [Kind],
    ret: Kind,
    settable: bool,
    doc: &'static str,
) -> Builtin {
    Builtin {
        recv,
        name,
        args,
        ret,
        settable,
        doc,
    }
}

/// All builtins. The index in this table is the builtin's id in bytecode.
pub static BUILTINS: &[Builtin] = &[
    // Global functions.
    b(Global, "years", &[Num], Num, false, "n years, as an age"),
    b(Global, "days", &[Num], Num, false, "n days"),
    b(
        Global,
        "min",
        &[Num, Num],
        Num,
        false,
        "smaller of two numbers",
    ),
    b(
        Global,
        "max",
        &[Num, Num],
        Num,
        false,
        "larger of two numbers",
    ),
    b(Global, "abs", &[Num], Num, false, "absolute value"),
    b(
        Global,
        "clamp",
        &[Num, Num, Num],
        Num,
        false,
        "clamp(x, lo, hi)",
    ),
    b(
        Global,
        "chance",
        &[Num],
        Bool,
        false,
        "true with the given probability (0..1), from the deterministic stream",
    ),
    // Person.
    b(Person, "age", &[], Num, false, "age in years"),
    b(
        Person,
        "stage",
        &[],
        Sym,
        false,
        "life stage id (infant, child, youth, adult, elder)",
    ),
    b(Person, "sex", &[], Sym, false, "female or male"),
    b(
        Person,
        "generation",
        &[],
        Num,
        false,
        "generation number, founders are 0",
    ),
    b(Person, "health", &[], Num, true, "health 0..1"),
    b(Person, "frailty", &[], Num, false, "inbreeding burden 0..1"),
    b(Person, "money", &[], Num, true, "money held"),
    b(Person, "reputation", &[], Num, true, "reputation -1..1"),
    b(
        Person,
        "skill",
        &[],
        Num,
        true,
        "skill at the current occupation 0..1",
    ),
    b(
        Person,
        "need",
        &[Sym],
        Num,
        false,
        "need pressure 0..1 (higher is worse)",
    ),
    b(Person, "trait", &[Sym], Num, false, "trait value 0..1"),
    b(
        Person,
        "has_tag",
        &[Sym],
        Bool,
        false,
        "has an unexpired tag",
    ),
    b(
        Person,
        "add_tag",
        &[Sym, Num],
        Void,
        false,
        "add_tag(tag, days); 0 days is permanent",
    ),
    b(Person, "remove_tag", &[Sym], Void, false, "remove a tag"),
    b(Person, "occupation", &[], Sym, false, "role id, or nothing"),
    b(Person, "set_occupation", &[Sym], Void, false, "take a role"),
    b(Person, "partner", &[], Person, false, "partner, or nobody"),
    b(Person, "single", &[], Bool, false, "has no partner"),
    b(Person, "pregnant", &[], Bool, false, "is pregnant"),
    b(Person, "mother", &[], Person, false, "mother, or nobody"),
    b(Person, "father", &[], Person, false, "father, or nobody"),
    b(
        Person,
        "children",
        &[],
        PersonList,
        false,
        "living children",
    ),
    b(Person, "household", &[], Household, false, "own household"),
    b(Person, "place", &[], Place, false, "where they live"),
    b(
        Person,
        "rel",
        &[Person],
        Rel,
        false,
        "this person's view of another",
    ),
    b(
        Person,
        "remembers",
        &[Sym],
        Bool,
        false,
        "has a memory of this kind",
    ),
    b(
        Person,
        "remembers_about",
        &[Sym, Person],
        Bool,
        false,
        "has a memory of this kind about someone",
    ),
    b(
        Person,
        "memory",
        &[Sym, Num, Num],
        Void,
        false,
        "memory(kind, valence -1..1, salience 0..1)",
    ),
    b(
        Person,
        "memory_about",
        &[Sym, Person, Num, Num],
        Void,
        false,
        "memory about another person",
    ),
    b(Person, "goal", &[Sym], Bool, false, "pursuing this goal"),
    b(
        Person,
        "set_need",
        &[Sym, Num],
        Void,
        false,
        "set a need's pressure",
    ),
    b(
        Person,
        "add_need",
        &[Sym, Num],
        Void,
        false,
        "add to a need's pressure",
    ),
    b(
        Person,
        "kill",
        &[Sym],
        Void,
        false,
        "die of the named cause",
    ),
    b(
        Person,
        "travel_to",
        &[Sym],
        Void,
        false,
        "move to the named place",
    ),
    b(
        Person,
        "same_place",
        &[Person],
        Bool,
        false,
        "lives in the same place",
    ),
    b(
        Person,
        "kinship",
        &[Person],
        Num,
        false,
        "kinship coefficient 0..1",
    ),
    b(Person, "alive", &[], Bool, false, "is alive"),
    b(Person, "employed", &[], Bool, false, "has an occupation"),
    b(
        Person,
        "can_work",
        &[],
        Bool,
        false,
        "their life stage allows work",
    ),
    b(
        Person,
        "can_court",
        &[],
        Bool,
        false,
        "their life stage allows courting",
    ),
    b(
        Person,
        "partner_with",
        &[Person],
        Void,
        false,
        "become partners with another free person",
    ),
    // Relationships.
    b(Rel, "affinity", &[], Num, true, "liking -1..1"),
    b(Rel, "trust", &[], Num, true, "trust 0..1"),
    b(Rel, "familiarity", &[], Num, true, "familiarity 0..1"),
    // Households.
    b(Household, "size", &[], Num, false, "members"),
    b(Household, "budget", &[], Num, true, "household money"),
    b(Household, "members", &[], PersonList, false, "members"),
    b(Household, "head", &[], Person, false, "eldest adult member"),
    // Places.
    b(Place, "population", &[], Num, false, "living inhabitants"),
    b(Place, "food", &[], Num, true, "food stock"),
    b(Place, "food_price", &[], Num, false, "price of food"),
    b(
        Place,
        "prosperity",
        &[],
        Num,
        true,
        "prosperity multiplier on wages",
    ),
    b(
        Place,
        "has_modifier",
        &[Sym],
        Bool,
        false,
        "an unexpired modifier is active",
    ),
    b(
        Place,
        "add_modifier",
        &[Sym, Num],
        Void,
        false,
        "add_modifier(tag, days)",
    ),
    b(
        Place,
        "persons",
        &[],
        PersonList,
        false,
        "living inhabitants",
    ),
    b(
        Place,
        "immigrate",
        &[Num],
        Void,
        false,
        "n newcomers settle here",
    ),
    // World.
    b(World, "year", &[], Num, false, "calendar year"),
    b(World, "month", &[], Num, false, "month 1..12"),
    b(
        World,
        "season",
        &[],
        Sym,
        false,
        "spring, summer, autumn or winter",
    ),
    b(World, "population", &[], Num, false, "living population"),
    b(World, "tension", &[], Num, false, "director tension 0..1"),
    b(
        World,
        "persons",
        &[],
        PersonList,
        false,
        "all living persons",
    ),
    b(
        World,
        "spawn_storylet",
        &[Sym, Num, Person, Person],
        Void,
        false,
        "spawn_storylet(id, days, a, b)",
    ),
];

/// Find a member by receiver kind and name; returns its id and entry.
#[must_use]
pub fn find_builtin(recv: Kind, name: &str) -> Option<(u16, &'static Builtin)> {
    BUILTINS
        .iter()
        .enumerate()
        .find(|(_, b)| b.recv == recv && b.name == name)
        .and_then(|(i, b)| Some((u16::try_from(i).ok()?, b)))
}

/// The builtin table as Markdown, for `ie docs builtins`.
#[must_use]
pub fn markdown_docs() -> String {
    let mut out = String::from(
        "# Expression builtins\n\n| On | Member | Arguments | Gives | Settable | What |\n|---|---|---|---|---|---|\n",
    );
    for b in BUILTINS {
        let args = b
            .args
            .iter()
            .map(|a| a.name())
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "| {} | `{}` | {} | {} | {} | {} |\n",
            b.recv.name(),
            b.name,
            args,
            b.ret.name(),
            if b.settable { "yes" } else { "" },
            b.doc
        ));
    }
    out
}
