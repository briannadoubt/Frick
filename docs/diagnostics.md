# CLI failure diagnostics

Read the JSON error on stderr when a CLI command exits unsuccessfully.
`--pretty` changes whitespace only. Branch on `error.code` and
`error.recovery.cause`. The message can change between releases.

Within `error.recovery`, `field` identifies a logical input, file or
details field. `resource` names the affected subsystem and `instruction`
describes the next step. `command` may be null. `destructive` signals that
the original operation may modify critical state. `verify` suggests a
follow-up check. Review the active environment and target before running it.
These static suggestions omit user-supplied values, including credentials,
paths and production confirmations. Do not forward raw error bodies to logs
without reviewing the message and details for sensitive data.

| Failure | Code | Cause | Field | Follow-up |
| --- | --- | --- | --- | --- |
| Invalid argument | `cli.usage` | `invalid_input` | `arguments` | `frick help` |
| Missing local tools or busy port | `init.prerequisites` | `starter_prerequisites` | `details.fixes` | Correct the listed issues and repeat `init --check` |
| Starter dependency installation | `init.install` | `dependency_install` | `package.json` | Review the manifest and package registry |
| Invalid active schema | `schema.invalid` | `invalid_schema` | `schema` | `frick schema check` |
| Migration refused | `cli.refused` | `migration_refused` | `environment` | Review authorization and inspect migration status |
| Migration storage failure | `cli.store` | `storage_failure` | `database` | Check the database target before inspecting migration status |

For starter failures use `error.details.missingTools`, `portAvailable`,
`port` and `localEnvironment` together. Multiple checks can fail at once.
For migrations, `frick migrate status` can create an absent SQLite file.
Verify that the target is the intended existing database before running it.
Never infer approval to apply a migration from a diagnostic.

### Locating a failure

For invalid exports, read `error.recovery.location`. A parse failure includes
the JSON line and column and a logical file name. External paths are labeled
`FRICK_SCHEMA_PATH`. Invalid port values are omitted and the field is named
instead. Starter prerequisite failures include a list of fixes. Project MCP
returns the same recovery object under `structuredContent.recovery` and omits
the raw message and details. A location can be absent when parsing never began.
