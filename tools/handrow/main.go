// handrow: which battle-menu row the hand cursor is on, from an 800x600 shot.
// Rows sit at y = 406, 426, 445, 464, 484 (the menu is bottom-aligned, so the last entry of
// any list is row 4). The hand is the brightest blob in x 36-62. Prints the row 0-4, or -1.
package main

import (
	"fmt"
	"image/png"
	"os"
)

func main() {
	f, err := os.Open(os.Args[1])
	if err != nil {
		fmt.Println(-1)
		os.Exit(1)
	}
	img, err := png.Decode(f)
	if err != nil {
		fmt.Println(-1)
		os.Exit(1)
	}
	rows := []int{406, 426, 445, 464, 484}
	best, bi := 0, -1
	for i, y := range rows {
		n := 0
		for yy := y - 7; yy <= y+7; yy++ {
			for x := 36; x <= 62; x++ {
				r, g, b, _ := img.At(x, yy).RGBA()
				if r > 0xD000 && g > 0xD000 && b > 0xD000 {
					n++
				}
			}
		}
		if n > best {
			best, bi = n, i
		}
	}
	if best < 20 {
		bi = -1
	}
	if len(os.Args) > 2 {
		fmt.Fprintln(os.Stderr, "white", best)
	}
	fmt.Println(bi)
}
