// framediff compares frame dumps (binary PPM, P6, 8-bit) pixel by pixel.
//
//	framediff [-heat out.png] [-side out.png] [-t 8] a.ppm b.ppm [a2.ppm b2.ppm ...]
//
// One tab-separated line per pair: size, pixels that differ in any channel,
// pixels over the threshold (max channel difference > t), the largest channel
// difference, mean absolute difference per channel, PSNR over RGB, and the
// bounding box of differing pixels. -heat writes the absolute difference
// (scaled x8, clamped) of the first pair as a PNG; -side writes a, b and the
// heat map next to each other. Exit code 0 always (a report, not a test).
package main

import (
	"bufio"
	"flag"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"io"
	"math"
	"os"
	"strconv"
)

type frame struct {
	w, h int
	pix  []byte // RGB
}

func readToken(r *bufio.Reader) (string, error) {
	var tok []byte
	for {
		c, err := r.ReadByte()
		if err != nil {
			if len(tok) > 0 {
				return string(tok), nil
			}
			return "", err
		}
		if c == '#' && len(tok) == 0 {
			if _, err := r.ReadString('\n'); err != nil {
				return "", err
			}
			continue
		}
		if c == ' ' || c == '\n' || c == '\r' || c == '\t' {
			if len(tok) > 0 {
				return string(tok), nil
			}
			continue
		}
		tok = append(tok, c)
	}
}

func readPPM(path string) (*frame, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	r := bufio.NewReaderSize(f, 1<<20)
	magic, err := readToken(r)
	if err != nil || magic != "P6" {
		return nil, fmt.Errorf("%s: not a binary PPM (P6)", path)
	}
	var v [3]int
	for i := range v {
		t, err := readToken(r)
		if err != nil {
			return nil, fmt.Errorf("%s: header: %v", path, err)
		}
		if v[i], err = strconv.Atoi(t); err != nil {
			return nil, fmt.Errorf("%s: header: %v", path, err)
		}
	}
	if v[2] != 255 {
		return nil, fmt.Errorf("%s: maxval %d, want 255", path, v[2])
	}
	fr := &frame{w: v[0], h: v[1], pix: make([]byte, v[0]*v[1]*3)}
	if _, err := io.ReadFull(r, fr.pix); err != nil {
		return nil, fmt.Errorf("%s: pixels: %v", path, err)
	}
	return fr, nil
}

func abs(a, b byte) int {
	if a > b {
		return int(a - b)
	}
	return int(b - a)
}

func main() {
	heat := flag.String("heat", "", "write the first pair's difference (x8) as PNG")
	side := flag.String("side", "", "write the first pair as a | b | difference PNG")
	thr := flag.Int("t", 8, "threshold: a pixel counts as over when a channel differs by more")
	flag.Parse()
	args := flag.Args()
	if len(args) < 2 || len(args)%2 != 0 {
		fmt.Fprintln(os.Stderr, "usage: framediff [-heat out.png] [-side out.png] [-t 8] a.ppm b.ppm [...]")
		os.Exit(2)
	}
	fmt.Println("a\tb\tsize\tdiff_px\tdiff_pct\tover_t_px\tover_t_pct\tmax\tmean_r\tmean_g\tmean_b\tpsnr_db\tbbox")
	for i := 0; i < len(args); i += 2 {
		a, err := readPPM(args[i])
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
			continue
		}
		b, err := readPPM(args[i+1])
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
			continue
		}
		if a.w != b.w || a.h != b.h {
			fmt.Printf("%s\t%s\t%dx%d vs %dx%d\tsize mismatch\n", args[i], args[i+1], a.w, a.h, b.w, b.h)
			continue
		}
		n := a.w * a.h
		var diff, over, maxd int
		var sum [3]float64
		var sq float64
		x0, y0, x1, y1 := a.w, a.h, -1, -1
		for p := 0; p < n; p++ {
			m := 0
			for ch := 0; ch < 3; ch++ {
				d := abs(a.pix[p*3+ch], b.pix[p*3+ch])
				sum[ch] += float64(d)
				sq += float64(d * d)
				if d > m {
					m = d
				}
			}
			if m == 0 {
				continue
			}
			diff++
			if m > *thr {
				over++
			}
			if m > maxd {
				maxd = m
			}
			x, y := p%a.w, p/a.w
			if x < x0 {
				x0 = x
			}
			if y < y0 {
				y0 = y
			}
			if x > x1 {
				x1 = x
			}
			if y > y1 {
				y1 = y
			}
		}
		psnr := "inf"
		if sq > 0 {
			mse := sq / float64(n*3)
			psnr = fmt.Sprintf("%.2f", 10*math.Log10(255*255/mse))
		}
		bbox := "-"
		if x1 >= 0 {
			bbox = fmt.Sprintf("%d,%d-%d,%d", x0, y0, x1, y1)
		}
		fmt.Printf("%s\t%s\t%dx%d\t%d\t%.3f\t%d\t%.3f\t%d\t%.3f\t%.3f\t%.3f\t%s\t%s\n",
			args[i], args[i+1], a.w, a.h, diff, 100*float64(diff)/float64(n), over,
			100*float64(over)/float64(n), maxd, sum[0]/float64(n), sum[1]/float64(n),
			sum[2]/float64(n), psnr, bbox)
		if i == 0 && (*heat != "" || *side != "") {
			writeImages(a, b, *heat, *side)
		}
	}
}

func writeImages(a, b *frame, heat, side string) {
	h := image.NewRGBA(image.Rect(0, 0, a.w, a.h))
	for p := 0; p < a.w*a.h; p++ {
		var c [3]uint8
		for ch := 0; ch < 3; ch++ {
			d := abs(a.pix[p*3+ch], b.pix[p*3+ch]) * 8
			if d > 255 {
				d = 255
			}
			c[ch] = uint8(d)
		}
		h.Set(p%a.w, p/a.w, color.RGBA{c[0], c[1], c[2], 255})
	}
	if heat != "" {
		save(heat, h)
	}
	if side != "" {
		s := image.NewRGBA(image.Rect(0, 0, a.w*3, a.h))
		for p := 0; p < a.w*a.h; p++ {
			x, y := p%a.w, p/a.w
			s.Set(x, y, color.RGBA{a.pix[p*3], a.pix[p*3+1], a.pix[p*3+2], 255})
			s.Set(x+a.w, y, color.RGBA{b.pix[p*3], b.pix[p*3+1], b.pix[p*3+2], 255})
			s.Set(x+2*a.w, y, h.At(x, y))
		}
		save(side, s)
	}
}

func save(path string, img image.Image) {
	f, err := os.Create(path)
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		return
	}
	defer f.Close()
	if err := png.Encode(f, img); err != nil {
		fmt.Fprintln(os.Stderr, err)
	}
}
