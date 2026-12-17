#pragma once
// Merging several mods' changes to one game text or data file (host code).
//
// A mod changes a file in two ways, and may use both:
//   files/<archive path>        a whole edited copy of the file
//   patch/<archive path>.txt    a patch: one line per string or data field
// Each mod's version of the file is diffed against the archive original unit
// by unit (text_formats.h keys). Changes to different units from different
// mods all apply. When two mods change the same string, identical bytes count
// once ("identical"); otherwise the higher-ranked mod wins ("priority").
// Data records merge byte by byte the same way, so two mods that change
// different fields of one record both apply. A whole copy whose units no
// longer line up with the original (strings added or removed) cannot be
// merged: the best-ranked such copy is used as it is, with only its own mod's
// patch on top, and the other mods' changes are reported as "needs-patch".
//
// Patch file syntax (UTF-8):
//   # comment                    ('#' first on the line)
//   s 12 = New text              string: key, '=', one optional space, text
//   p 2 w 8 14 = {00}{00}Vaan
//   p 13 r 1 0x1A u8 = 40        data field: record, byte offset, type, op, value
//   p 13 r 1 0x12 u16 *= 0.5
//   add p 13 r mysword = r 1     new record: a copy of original record 1 ...
//   add r mysword = 00 1a ff ... ... or every byte of the record in hex
//   remove p 13 r 5              drop original record 5
//   remove s 40                  drop a string or word entry (later ones move
//   remove p 2 w 8 544             down one index; an st2e table that pairs
//                                  a record with each string drops it too)
//   e 3 0x1C = 01 00 ff          EBP2 section 3: same-size bytes at an offset
//   e 4 file sec4.bin            EBP2 section 4: replaced by a file beside the
//                                  patch (any size; later sections move)
// Text: "\n" is a line break, "\\" a backslash, "{XX}" a raw game byte
// (ff12text.py text form). Field types: u8 u16 u32 i8 i16 i32 f32
// (little-endian). Operations, in the order they apply after the merge:
//   =   set (merges like a whole copy's change: the higher rank wins)
//   =?  set if no other mod changed the field ("set-if-original")
//   +=  -=  *=  add, subtract, multiply (integers round and saturate)
//   |=  &~=  set bits, clear bits (integer types)
// Relative operations from every mod apply, lowest-ranked mod first, on top
// of the merged value ("operation" in the report when several mods do it).
//
// Record lists (data tables only: st2e files or pack sections without
// strings) merge by key, not by position. An original record is keyed by its
// original index; an added record by the name its mod gave it, so field lines
// from any mod can address it ("p 13 r mysword 0x1A u8 = 60"). Removals and
// additions from several mods all apply ("merged"); the same removal or the
// same addition twice counts once ("identical"). A record one mod removes and
// another changes goes by rank ("priority"). Added records follow the kept
// original ones, lowest-ranked mod first; the report gives each its final
// index. With a ResourceRegistry, named additions instead keep permanent
// absolute indices and inactive additions retain template-filled gaps.
// A whole copy with a different record count is lined up with the
// original by record content: its new records count as additions.
//
// A compatibility patch mod (Source::patch_for) also claims what it sets to
// the original value, and its "=" lines discard the relative operations of
// the mods it patches on the same field.
//
// Removed strings: the same removal from several mods counts once
// ("identical"); a removal by one mod and an edit of the same string by
// another is "needs-patch" (the higher rank decides meanwhile). EBP2 section
// bytes merge byte by byte like records ("identical", "priority", "merged").
// A section file replaces the whole section: the best-ranked file wins, and
// other mods' files or bytes for that section are "needs-patch" unless equal.
// The winner's own byte edits apply on top of its file.

#include <string>
#include <vector>

#include "text_formats.h"

namespace ffxii::text {

class ResourceRegistry;

enum class FieldType { kU8, kU16, kU32, kI8, kI16, kI32, kF32 };
enum class FieldOpKind { kSet, kSetIfOriginal, kAdd, kSub, kMul, kOr, kClear };

struct FieldOp {
  std::string record;  // normalized record key ("p 13 r 1")
  size_t offset = 0;
  FieldType type = FieldType::kU8;
  FieldOpKind op = FieldOpKind::kSet;
  double value = 0;     // f32 values and multipliers
  long long ivalue = 0; // integer values and bit masks
  std::string text;     // the line as written, for the report
};

struct RecordAdd {
  std::string key;   // normalized record key ("p 13 r mysword")
  std::string from;  // original record to copy ("p 13 r 1"), or empty
  Bytes bytes;       // the record, when `from` is empty
  std::string text;  // the line as written, for the report
};

// "e <k> <offset> = <hex bytes>": same-size bytes in EBP2 section k.
struct SectionEdit {
  int section = 0;
  size_t offset = 0;
  Bytes bytes;
  std::string text;  // the line as written, for the report
};

// "e <k> file <path>": EBP2 section k replaced by a file beside the patch.
struct SectionFile {
  int section = 0;
  std::string path;     // as written, relative to the patch's folder
  bool loaded = false;  // set by the caller once `bytes` holds the file
  Bytes bytes;
  std::string text;
};

struct Patch {
  Replacements strings;
  std::vector<FieldOp> ops;
  std::vector<RecordAdd> adds;
  std::vector<std::string> removes;         // normalized record keys
  std::vector<std::string> string_removes;  // normalized string/word keys
  std::vector<SectionEdit> section_edits;
  std::vector<SectionFile> section_files;
};

// Parses a patch file. Errors name the line; bad lines are skipped.
Patch ParsePatch(const std::string& src, std::vector<std::string>& errors);

struct Source {
  std::string mod;    // mod id, for the report
  bool has_file = false;
  Bytes file;         // whole edited copy (has_file)
  Patch patch;
  std::string registry_scope;  // archive path when stable resource ids are enabled
  std::vector<std::string> patch_for;  // mod ids this one is a compatibility patch for
};

struct MergeResult {
  Bytes out;
  size_t changed = 0;              // units changed, added or removed
  std::vector<std::string> notes;  // overlaps, identical changes, problems
};

// Merges `sources` (best-ranked first) onto `base`, the archive original.
// Returns false only when base is not a supported file; problems with a
// single source (bad key, unencodable text, changed structure) are notes.
bool Merge(const Bytes& base, const std::vector<Source>& sources, MergeResult& res, std::string& err,
           ResourceRegistry* registry = nullptr);

}  // namespace ffxii::text
