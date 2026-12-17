#pragma once
// Game text containers as raw byte strings (host code, no guest state).
// Layouts: analysis/formats/text.md; tools/ff12text.py is the reference.
//
// Each format splits into "units": one string of an EBP2 script or st2e
// table, one entry of a word table. A unit is addressed by a key:
//   s <i>              string i (EBP2, st2e)
//   w <t> <e>          entry e of word sub-table t
//   p <k> s <i>        string i of pack section k
//   p <k> w <t> <e>    entry e of sub-table t of pack section k

#include <cstdint>
#include <map>
#include <set>
#include <string>
#include <vector>

namespace ffxii::text {

using Bytes = std::vector<uint8_t>;

enum class Kind { kNone, kEbp, kSt2e, kWords, kPack };

Kind Detect(const Bytes& d);
const char* KindName(Kind k);

// Text form (ff12text.py) to game bytes, without a terminator: UTF-8 glyphs
// from the character table, "\n" as 0x02, "{XX XX}" as raw bytes. A string
// starting with "{ex00}" becomes "ex00" + UTF-16LE (st2e menu names); the
// st2e terminator rules are applied by Rebuild. `allow_nul` permits 00 bytes
// (word entries). Returns false with `err` set on a character with no byte.
bool Encode(const std::string& text, bool allow_nul, Bytes& out, std::string& err);

// Text form per key (ff12text.py), and encoded unit bytes per key. Unit
// bytes are as stored: an EBP2 string without its terminator, an st2e string
// with it, a word entry with its zero padding (a multiple of 4 bytes).
using Replacements = std::map<std::string, std::string>;
using RawUnits = std::map<std::string, Bytes>;

// The units of d.
bool Units(const Bytes& d, RawUnits& out, std::string& err);

// Encodes text replacements for d (a word entry keeps the original's
// trailing zero count, unless the text itself ends in "{00}": then those
// zeros are the padding, rounded up to 4 bytes). Fails on a key d does not have or a character with
// no game byte. Keys are normalized to single spaces in `out`.
bool EncodeUnits(const Bytes& d, const Replacements& rep, RawUnits& out, std::string& err);

// d with the given units replaced, laid out as ff12text.py does: no
// replacements give back d unchanged.
bool RebuildRaw(const Bytes& d, const RawUnits& rep, Bytes& out, std::string& err);

// The same, also dropping the string units in `removes` (keys as in Units):
// an EBP2 or st2e string (with its record, when an st2e table pairs one
// record with each string) or a word entry. Later units move down one index.
bool RebuildRaw(const Bytes& d, const RawUnits& rep, const std::set<std::string>& removes, Bytes& out,
                std::string& err);

// EBP2 sections: section k's offset is the u32 at header slot 0x10 + 4k
// (section 2 is the text). A section runs up to the next section start.
bool IsEbp(const Bytes& d);
// The bytes of section k up to the next section; false if d is not EBP2 or
// has no section k.
bool EbpSection(const Bytes& d, int k, Bytes& out);
// d with section k replaced by `sec`, padded with zeros so the next section
// keeps its alignment (up to 0x40); later section offsets move with it.
bool EbpReplaceSection(const Bytes& d, int k, const Bytes& sec, Bytes& out, std::string& err);

// Pack containers (such as battle_pack.bin: a count, section offsets, sections
// aligned to 8): the same by section number, for any kind of section.
bool IsPack(const Bytes& d);
bool PackSection(const Bytes& d, int k, Bytes& out);
bool PackReplaceSection(const Bytes& d, int k, const Bytes& sec, Bytes& out, std::string& err);

// The record list of an st2e data table (no strings), whose records can be
// added and removed. Keyed by prefix: "" for a file that is one table,
// "p <k> " for pack section k. Their units are "<prefix>r <i>".
struct DataTable {
  size_t record_size = 0;
  std::vector<Bytes> records;
};
using DataTables = std::map<std::string, DataTable>;
DataTables Tables(const Bytes& d);

// d with the record list of one data table replaced (any count above zero,
// each record record_size bytes). A block behind the records moves with its
// header offset.
bool SetRecords(const Bytes& d, const std::string& prefix, const std::vector<Bytes>& records, Bytes& out,
                std::string& err);

// EncodeUnits, then RebuildRaw.
bool Rebuild(const Bytes& d, const Replacements& rep, Bytes& out, std::string& err);

}  // namespace ffxii::text
