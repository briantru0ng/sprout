//! the groups and categories you add yourself. a category sits inside a group, and a group beside
//! the built-in ones, so every total and limit works for them without knowing they exist.

use crate::categories::{
    GROUPS, INCOME, NOT_SPENDING, UNCATEGORIZED, is_income, is_known, is_move, label,
};
use crate::store::match_transfers;
use std::collections::HashMap;
use crate::sqlite::Db;

/// plenty for one household, and it keeps the list you pick from readable
pub const MAX_OWN: usize = 50;
/// more would leave the ring on the dashboard unreadable
pub const MAX_HEADS: usize = 12;
/// the colours an added group can have, by their class in the style sheet
pub const COLORS: &[&str] = &[
    "cyan",
    "brown",
    "slate",
    "home",
    "food",
    "transport",
    "shopping",
    "fun",
    "health",
    "bills",
    "transfers",
    "other",
];

/// one added category.
pub struct Own {
    pub id: i64,
    pub group: String,
    pub name: String,
    pub slug: String,
}

/// one added group. things can be filed right under it, so its slug is a category too.
pub struct Head {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub is_income: bool,
}

/// everything added, read once per request.
pub struct Names {
    list: Vec<Own>,
    heads: Vec<Head>,
}

impl Names {
    /// reads them in the order they were added.
    pub fn load(db: &Db) -> Result<Names, String> {
        let rows = db.rows(
            "SELECT id, parent, name FROM own_categories ORDER BY id",
            &[],
        )?;
        let list = rows.iter().map(|row| Own {
            id: row.int(0),
            group: row.text(1),
            name: row.text(2),
            slug: slug_of(&row.text(1), row.int(0)),
        });
        let rows = db.rows(
            "SELECT id, name, is_income FROM own_groups ORDER BY id",
            &[],
        )?;
        let heads = rows.iter().map(|row| Head {
            id: row.int(0),
            name: row.text(1),
            slug: head_slug(row.int(0), row.int(2) == 1),
            is_income: row.int(2) == 1,
        });
        Ok(Names {
            list: list.collect(),
            heads: heads.collect(),
        })
    }

    /// nothing added, for checks that need none.
    #[cfg(test)]
    pub fn none() -> Names {
        Names {
            list: vec![],
            heads: vec![],
        }
    }

    /// all the added categories.
    pub fn all(&self) -> &[Own] {
        &self.list
    }

    /// all the added groups.
    pub fn heads(&self) -> &[Head] {
        &self.heads
    }

    /// every spending group as (slug, name), the built-in ones first.
    pub fn spending(&self) -> Vec<(&str, &str)> {
        let added = self.heads.iter().filter(|head| !head.is_income);
        let built_in = GROUPS.iter().map(|group| (group.slug, group.name));
        built_in
            .chain(added.map(|head| (head.slug.as_str(), head.name.as_str())))
            .collect()
    }

    /// the label shown for any category, built in or added.
    pub fn label(&self, slug: &str) -> String {
        let head = self.heads.iter().find(|head| head.slug == slug);
        let own = self.list.iter().find(|own| own.slug == slug);
        own.map(|own| &own.name)
            .or(head.map(|head| &head.name))
            .map_or_else(|| label(slug).to_string(), String::clone)
    }

    /// the name of a group or a category, whichever this is.
    pub fn title(&self, slug: &str) -> String {
        let group = GROUPS.iter().find(|group| group.slug == slug);
        group.map_or_else(|| self.label(slug), |group| group.name.to_string())
    }

    /// true for a category that exists, built in or added.
    pub fn is_known(&self, slug: &str) -> bool {
        is_known(slug)
            || self.list.iter().any(|own| own.slug == slug)
            || self.heads.iter().any(|head| head.slug == slug)
    }

    /// true for a group you can add to, spending or not.
    pub fn is_group(&self, slug: &str) -> bool {
        GROUPS.iter().any(|known| known.slug == slug)
            || NOT_SPENDING.iter().any(|(known, _, _)| *known == slug)
            || self.heads.iter().any(|head| head.slug == slug)
    }

    /// true for a spending group or a category in one, which is what a limit can be set for.
    pub fn can_limit(&self, slug: &str) -> bool {
        slug != UNCATEGORIZED
            && !is_move(slug)
            && !is_income(slug)
            && (self.is_group(slug) || self.is_known(slug))
    }

    /// what the csv shows. an added slug is only a number, so its name goes there.
    pub fn exported(&self, slug: &str) -> String {
        let head = |slug: &str| {
            let found = self.heads.iter().find(|head| head.slug == slug);
            found.map(|head| {
                let name = head.name.to_lowercase();
                if head.is_income {
                    format!("{INCOME}.{name}")
                } else {
                    name
                }
            })
        };
        match self.list.iter().find(|own| own.slug == slug) {
            Some(own) => {
                let group = head(&own.group).unwrap_or_else(|| own.group.clone());
                format!("{group}.{}", own.name.to_lowercase())
            }
            None => head(slug).unwrap_or_else(|| slug.to_string()),
        }
    }

    /// true when a group already has something by this name, other than `except` itself.
    pub fn is_taken(&self, group: &str, name: &str, except: Option<i64>) -> bool {
        let built_in = GROUPS.iter().map(|known| (known.slug, known.subs));
        let built_in = built_in.chain(NOT_SPENDING.iter().map(|(slug, _, subs)| (*slug, *subs)));
        let mut inside = built_in.filter(|(slug, _)| *slug == group);
        let mut own = self.list.iter();
        inside.any(|(_, subs)| subs.iter().any(|(_, other)| is_same(other, name)))
            // a group you added is on its own list, for what fits none of its categories
            || self.heads.iter().any(|head| head.slug == group && is_same(&head.name, name))
            || own.any(|own| own.group == group && Some(own.id) != except && is_same(&own.name, name))
    }

    /// true when there is already a group by this name, other than `except` itself.
    pub fn is_head_taken(&self, name: &str, except: Option<i64>) -> bool {
        let built_in = GROUPS.iter().map(|group| group.name);
        let mut built_in = built_in.chain(NOT_SPENDING.iter().map(|(_, name, _)| *name));
        built_in.any(|other| is_same(other, name))
            || is_same("Uncategorized", name)
            || is_same(label(INCOME), name)
            || self
                .heads
                .iter()
                .any(|head| Some(head.id) != except && is_same(&head.name, name))
    }
}

/// true for names that differ only in capitals.
fn is_same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// an added category is stored by number, so it can be renamed without touching a purchase.
fn slug_of(group: &str, id: i64) -> String {
    format!("{group}.own{id}")
}

/// an added group's slug. one for money in sits under income, so every test for income holds.
fn head_slug(id: i64, is_income: bool) -> String {
    if is_income {
        format!("{INCOME}.group{id}")
    } else {
        format!("group{id}")
    }
}

/// adds a group and returns its slug.
pub fn add_head(db: &Db, name: &str, is_income: bool) -> Result<String, String> {
    let sql = "INSERT INTO own_groups (name, is_income) VALUES (?, ?) RETURNING id";
    let rows = db.rows(sql, &[name.into(), is_income.into()])?;
    let row = rows.first().ok_or("the new group wasn't saved")?;
    Ok(head_slug(row.int(0), is_income))
}

/// changes a group's name.
pub fn rename_head(db: &Db, id: i64, name: &str) -> Result<(), String> {
    let sql = "UPDATE own_groups SET name = ? WHERE id = ?";
    db.run(sql, &[name.into(), id.into()]).map(|_| ())
}

/// removes a group with the categories inside it.
pub fn remove_head(db: &Db, names: &Names, head: &Head) -> Result<(), String> {
    db.atomic(|| {
        for own in names.all().iter().filter(|own| own.group == head.slug) {
            forget(db, &own.slug)?;
        }
        forget(db, &head.slug)?;
        let slug = head.slug.as_str();
        db.run(
            "DELETE FROM own_categories WHERE parent = ?",
            &[slug.into()],
        )?;
        db.run("DELETE FROM own_groups WHERE id = ?", &[head.id.into()])?;
        match_transfers(db)
    })
}

/// undoes everything that points at a category. what was filed there goes back to how it was
/// sorted before you chose.
fn forget(db: &Db, slug: &str) -> Result<(), String> {
    for sql in [
        "UPDATE transactions SET user_category = NULL WHERE user_category = ?",
        "DELETE FROM rules WHERE category = ?",
        "DELETE FROM guesses WHERE category = ?",
        "DELETE FROM limits WHERE category = ?",
        "DELETE FROM looks WHERE slug = ?",
    ] {
        db.run(sql, &[slug.into()])?;
    }
    Ok(())
}

/// a chosen icon and colour, either of which can be missing.
type Look = (Option<String>, Option<String>);

/// the chosen icon and colour of each group and category that has one.
pub fn looks(db: &Db) -> Result<HashMap<String, Look>, String> {
    let rows = db.rows("SELECT slug, icon, color FROM looks", &[])?;
    let list = rows.iter();
    Ok(list
        .map(|row| (row.text(0), (row.opt_text(1), row.opt_text(2))))
        .collect())
}

/// keeps an icon and a colour. without either it looks the way it came.
pub fn set_look(
    db: &Db,
    slug: &str,
    icon: Option<&str>,
    color: Option<&str>,
) -> Result<(), String> {
    if icon.is_none() && color.is_none() {
        return db
            .run("DELETE FROM looks WHERE slug = ?", &[slug.into()])
            .map(|_| ());
    }
    let sql = "INSERT INTO looks VALUES (?, ?, ?)
        ON CONFLICT(slug) DO UPDATE SET icon = excluded.icon, color = excluded.color";
    db.run(sql, &[slug.into(), icon.into(), color.into()])
        .map(|_| ())
}

/// adds a category to a group and returns its slug.
pub fn add(db: &Db, group: &str, name: &str) -> Result<String, String> {
    let sql = "INSERT INTO own_categories (parent, name) VALUES (?, ?) RETURNING id";
    let rows = db.rows(sql, &[group.into(), name.into()])?;
    let row = rows.first().ok_or("the new category wasn't saved")?;
    Ok(slug_of(group, row.int(0)))
}

/// changes a name. false when the category is gone.
pub fn rename(db: &Db, id: i64, name: &str) -> Result<bool, String> {
    let sql = "UPDATE own_categories SET name = ? WHERE id = ?";
    Ok(db.run(sql, &[name.into(), id.into()])? > 0)
}

/// removes a category.
pub fn remove(db: &Db, own: &Own) -> Result<(), String> {
    db.atomic(|| {
        forget(db, &own.slug)?;
        db.run("DELETE FROM own_categories WHERE id = ?", &[own.id.into()])?;
        match_transfers(db)
    })
}

/// true for a category you may file something under.
pub fn is_choice(names: &Names, slug: &str) -> bool {
    slug != UNCATEGORIZED && names.is_known(slug)
}
