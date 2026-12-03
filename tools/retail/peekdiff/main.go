// peekdiff compares two retail-compare logs: the retail proxy's ffxii_pad.log
// and the recomp log of the padqueue Luau mod (tools/retail/queue.luau).
// Both write "q <i> poll <p>: ..." step lines, "mark <name>" lines that start
// a snapshot, and "peek <VA>: <hex bytes>" lines.
//
//	go run ./tools/retail/peekdiff [-max 40] [-ignore va-va,...] <retail log> <recomp log>
//
// Prints the step results side by side, then per snapshot the byte ranges
// that differ (VA, retail bytes, recomp bytes).
package main

import (
	"bufio"
	"flag"
	"fmt"
	"os"
	"regexp"
	"sort"
	"strconv"
	"strings"
)

var (
	reStep = regexp.MustCompile(`q (\d+) poll (\d+): (until|wait) ([0-9A-F]+) (met after|gave up after|timed out)\s*(\d*)\s*(presses|polls)?,? value (\d+)`)
	reMark = regexp.MustCompile(`q (\d+) poll (\d+): mark (.*)$`)
	rePeek = regexp.MustCompile(`peek ([0-9A-F]+): ((?:[0-9A-F]{2} ?)+)`)
)

type step struct {
	idx, poll int
	text      string
}

type log struct {
	steps []step
	marks map[string]int     // mark -> poll
	order []string           // snapshot names in order
	snaps map[string]map[uint64]byte
}

func load(path string) *log {
	f, err := os.Open(path)
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(2)
	}
	defer f.Close()
	l := &log{marks: map[string]int{}, snaps: map[string]map[uint64]byte{}}
	cur := "start"
	l.order = append(l.order, cur)
	l.snaps[cur] = map[uint64]byte{}
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		line := sc.Text()
		if m := reMark.FindStringSubmatch(line); m != nil {
			cur = strings.TrimSpace(m[3])
			p, _ := strconv.Atoi(m[2])
			l.marks[cur] = p
			if _, ok := l.snaps[cur]; !ok {
				l.order = append(l.order, cur)
				l.snaps[cur] = map[uint64]byte{}
			}
			continue
		}
		if m := reStep.FindStringSubmatch(line); m != nil {
			i, _ := strconv.Atoi(m[1])
			p, _ := strconv.Atoi(m[2])
			l.steps = append(l.steps, step{i, p, strings.TrimSpace(m[3] + " " + m[5] + " " + m[6] + " " + m[7] + ", value " + m[8])})
			continue
		}
		if m := rePeek.FindStringSubmatch(line); m != nil {
			va, _ := strconv.ParseUint(m[1], 16, 64)
			for i, h := range strings.Fields(m[2]) {
				b, _ := strconv.ParseUint(h, 16, 8)
				l.snaps[cur][va+uint64(i)] = byte(b)
			}
		}
	}
	return l
}

type span struct{ lo, hi uint64 }

func main() {
	max := flag.Int("max", 40, "differing ranges to print per snapshot")
	ignore := flag.String("ignore", "", "VA ranges to skip, lo-hi hex, comma separated")
	flag.Parse()
	if flag.NArg() != 2 {
		fmt.Fprintln(os.Stderr, "usage: peekdiff [-max N] [-ignore lo-hi,...] <retail log> <recomp log>")
		os.Exit(2)
	}
	var skip []span
	for _, r := range strings.Split(*ignore, ",") {
		if p := strings.SplitN(r, "-", 2); len(p) == 2 {
			lo, _ := strconv.ParseUint(p[0], 16, 64)
			hi, _ := strconv.ParseUint(p[1], 16, 64)
			skip = append(skip, span{lo, hi})
		}
	}
	a, b := load(flag.Arg(0)), load(flag.Arg(1))

	fmt.Println("steps (retail | recomp):")
	n := len(a.steps)
	if len(b.steps) > n {
		n = len(b.steps)
	}
	same := 0
	for i := 0; i < n; i++ {
		var sa, sb string
		if i < len(a.steps) {
			sa = fmt.Sprintf("q%d poll %d %s", a.steps[i].idx, a.steps[i].poll, a.steps[i].text)
		}
		if i < len(b.steps) {
			sb = fmt.Sprintf("q%d poll %d %s", b.steps[i].idx, b.steps[i].poll, b.steps[i].text)
		}
		flagc := "  "
		if i < len(a.steps) && i < len(b.steps) && a.steps[i].idx == b.steps[i].idx && a.steps[i].text == b.steps[i].text {
			same++
		} else {
			flagc = "!="
		}
		fmt.Printf("  %s %-52s | %s\n", flagc, sa, sb)
	}
	fmt.Printf("  %d of %d step results equal\n", same, n)

	for _, name := range a.order {
		sa, sb := a.snaps[name], b.snaps[name]
		if sb == nil || len(sa) == 0 {
			continue
		}
		var vas []uint64
		for va := range sa {
			if _, ok := sb[va]; ok {
				vas = append(vas, va)
			}
		}
		sort.Slice(vas, func(i, j int) bool { return vas[i] < vas[j] })
		var diffs []span
		ndiff := 0
		for _, va := range vas {
			skipped := false
			for _, s := range skip {
				if va >= s.lo && va <= s.hi {
					skipped = true
				}
			}
			if skipped || sa[va] == sb[va] {
				continue
			}
			ndiff++
			if k := len(diffs); k > 0 && va <= diffs[k-1].hi+4 {
				diffs[k-1].hi = va
			} else {
				diffs = append(diffs, span{va, va})
			}
		}
		fmt.Printf("\nsnapshot %q (retail poll %d, recomp poll %d): %d bytes compared, %d differ in %d ranges\n",
			name, a.marks[name], b.marks[name], len(vas), ndiff, len(diffs))
		for i, d := range diffs {
			if i == *max {
				fmt.Printf("  ... %d more ranges\n", len(diffs)-i)
				break
			}
			var ha, hb []string
			for va := d.lo; va <= d.hi && va < d.lo+16; va++ {
				ha = append(ha, fmt.Sprintf("%02X", sa[va]))
				hb = append(hb, fmt.Sprintf("%02X", sb[va]))
			}
			fmt.Printf("  %X+%d: %s | %s\n", d.lo, d.hi-d.lo+1, strings.Join(ha, " "), strings.Join(hb, " "))
		}
	}
}
