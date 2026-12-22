use frick_schema::{FrickSchema, SchemaBuilder, builder::field};

pub(crate) fn starter_schema(
    name: &str,
    schema_id: &str,
    version: &str,
    hash: &str,
) -> Result<FrickSchema, impl std::fmt::Display> {
    // frick:schema:start
    SchemaBuilder::new(name, schema_id)
        .version(version)
        .revision(1)
        .hash(hash)
        .object("Item", 1, |o| {
            o.field(field::string("title", 1).required())
                .field(field::bool("done", 2).required())
                .field(field::timestamp("createdAt", 3))
                .index("byTitle", 1, ["title"])
        })
        .object("SharedDoc", 2, |o| {
            o.field(field::string("ownerUserId", 1).required())
                .field(field::string("content", 2).required())
                .field(field::string("leaderUserId", 3).required())
                .field(field::string("leaderState", 4).required())
                .field(field::int("memberLimit", 5))
                .field(field::string("ledgerAccounts", 6))
        })
        .build()
    // frick:schema:end
}
