#pragma once
// Extra jobs: license-board jobs beyond the game's twelve, added by mods
// (analysis/extra-jobs.md). A mod lists each one as
//   <mod>/jobs/extra/<id>.txt  first line the name, up to two more lines of description
//   <mod>/jobs/extra/<id>.bin  its license board ("licd", 24 x 24 license ids)
// with <id> from 12 to 119; the character record stores that id as its job.
// The job wheel gets pages (D-pad up and down), twelve jobs a page.

namespace ffxii::extra_jobs {

// Loads the extra jobs of the enabled mods and, when there are any, hooks
// the job getters and setters, the license checks, the job wheel and the text
// getter. Always hooks the post-load point, which turns job ids no enabled
// mod provides into "no job", so a save keeps working without its mod.
void Install();

}  // namespace ffxii::extra_jobs
