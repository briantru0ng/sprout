//! the categories you add yourself. each sits inside one of the groups, so every total,
//! limit and colour works for it without knowing it exists.

use crate::categories::{GROUPS, NOT_SPENDING, UNCATEGORIZED, is_known, label};
use crate::store::match_transfers;
use crate::sqlite::Db;

/// plenty for one household, and it keeps the list you pick from readable
pub const MAX_OWN: usize = 50;

/// one added category.
pub struct Own {
    pub id: i64,
    pub group: String,
    pub name: String,
    pub slug: String,
}

/// every added category, read once per request.
pub struct Names(Vec<Own>);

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
        Ok(Names(list.collect()))
    }

    /// no added categories, for checks that need none.
    #[cfg(test)]
    pub fn none() -> Names {
        Names(vec![])
    }

    /// all of them.
    pub fn all(&self) -> &[Own] {
        &self.0
    }

    /// the label shown for any category, built in or added.
    pub fn label(&self, slug: &str) -> String {
        let own = self.0.iter().find(|own| own.slug == slug);
        own.map_or_else(|| label(slug).to_string(), |own| own.name.clone())
    }

    /// true for a category that exists, built in or added.
    pub fn is_known(&self, slug: &str) -> bool {
        is_known(slug) || self.0.iter().any(|own| own.slug == slug)
    }

    /// what the csv shows. an added category's slug is only a number, so its name goes there.
    pub fn exported(&self, slug: &str) -> String {
        match self.0.iter().find(|own| own.slug == slug) {
            Some(own) => format!("{}.{}", own.group, own.name.to_lowercase()),
            None => slug.to_string(),
        }
    }

    /// true when a group already has something by this name, other than `except` itself.
    pub fn is_taken(&self, group: &str, name: &str, except: Option<i64>) -> bool {
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        let built_in = GROUPS.iter().map(|known| (known.slug, known.subs));
        let built_in = built_in.chain(NOT_SPENDING.iter().map(|(slug, _, subs)| (*slug, *subs)));
        let mut inside = built_in.filter(|(slug, _)| *slug == group);
        inside.any(|(_, subs)| subs.iter().any(|(_, other)| same(other)))
            || self
                .0
                .iter()
                .any(|own| own.group == group && Some(own.id) != except && same(&own.name))
    }
}

/// true for a group you can add to, spending or not.
pub fn is_group(slug: &str) -> bool {
    GROUPS.iter().any(|known| known.slug == slug)
        || NOT_SPENDING.iter().any(|(known, _, _)| *known == slug)
}

/// an added category is stored by number, so it can be renamed without touching a purchase.
fn slug_of(group: &str, id: i64) -> String {
    format!("{group}.own{id}")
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

/// removes a category. what was filed there goes back to how it was sorted before you chose.
pub fn remove(db: &Db, own: &Own) -> Result<(), String> {
    db.atomic(|| {
        let slug = own.slug.as_str();
        for sql in [
            "UPDATE transactions SET user_category = NULL WHERE user_category = ?",
            "DELETE FROM rules WHERE category = ?",
            "DELETE FROM guesses WHERE category = ?",
        ] {
            db.run(sql, &[slug.into()])?;
        }
        db.run("DELETE FROM own_categories WHERE id = ?", &[own.id.into()])?;
        match_transfers(db)
    })
}

/// true for a category you may file something under.
pub fn is_choice(names: &Names, slug: &str) -> bool {
    slug != UNCATEGORIZED && names.is_known(slug)
}
