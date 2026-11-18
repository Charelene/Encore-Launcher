package main

// ppcdis <image> <base hex> <start hex> <end hex> <ppc_opcode_table_gen.cc>: PowerPC + VMX128 disassembly of a
// big-endian memory image (instruction forms are read from Xenia's ppc_opcode_table_gen.cc at run time).
// Opcode lookup generated from Xenia's ppc_opcode_lookup_gen.cc; forms from ppc_opcode_table_gen.cc and
// operand fields from ppc_decode_data.h (BSD-3-Clause).
import (
	"bufio"
	"encoding/binary"
	"fmt"
	"os"
	"regexp"
	"strconv"
)

func bits(v uint32, lo, n uint) uint32 { return (v >> lo) & ((1 << n) - 1) }

func forms(path string) map[string]string {
	m := map[string]string{}
	f, _ := os.Open(path)
	defer f.Close()
	re := regexp.MustCompile(`INSTRUCTION\(0x[0-9a-f]+, "([^"]+)" *, (k[A-Za-z0-9_]+)`)
	s := bufio.NewScanner(f)
	for s.Scan() {
		if g := re.FindStringSubmatch(s.Text()); g != nil {
			m[g[1]] = g[2]
		}
	}
	return m
}

func operands(form string, w, pc uint32) string {
	rd, ra, rb := bits(w, 21, 5), bits(w, 16, 5), bits(w, 11, 5)
	simm := int32(int16(w & 0xffff))
	vd := bits(w, 21, 5) | bits(w, 2, 2)<<5
	va := bits(w, 16, 5) | bits(w, 5, 1)<<5 | bits(w, 10, 1)<<6
	vb := bits(w, 11, 5) | bits(w, 0, 2)<<5
	switch form {
	case "kD":
		return fmt.Sprintf("r%d, r%d, %d (0x%x)", rd, ra, simm, uint16(simm))
	case "kDS":
		return fmt.Sprintf("r%d, %d(r%d)", rd, simm&^3, ra)
	case "kI":
		li := int32(w&0x03fffffc) << 6 >> 6
		t := uint32(int32(pc) + li)
		if w&2 != 0 {
			t = uint32(li)
		}
		return fmt.Sprintf("0x%08x", t)
	case "kB":
		bd := int32(int16(w & 0xfffc))
		return fmt.Sprintf("bo %d, bi %d, 0x%08x", rd, ra, uint32(int32(pc)+bd))
	case "kVX128":
		return fmt.Sprintf("v%d, v%d, v%d", vd, va, vb)
	case "kVX128_1":
		return fmt.Sprintf("v%d, r%d, r%d", bits(w, 21, 5)|bits(w, 2, 2)<<5, ra, rb)
	case "kVX128_2":
		return fmt.Sprintf("v%d, v%d, v%d, v%d", vd, va, vb, bits(w, 6, 3))
	case "kVX128_3":
		return fmt.Sprintf("v%d, v%d, %d", vd, vb, bits(w, 16, 5))
	case "kVX128_4":
		return fmt.Sprintf("v%d, v%d, imm %d, z %d", vd, vb, bits(w, 16, 5), bits(w, 6, 2))
	case "kVX128_5":
		return fmt.Sprintf("v%d, v%d, v%d, sh %d", vd, va, vb, bits(w, 6, 4))
	case "kVX128_R":
		return fmt.Sprintf("v%d, v%d, v%d", vd, va, vb)
	case "kVX128_P":
		return fmt.Sprintf("v%d, v%d, perm 0x%x", vd, vb, bits(w, 16, 5)|bits(w, 6, 3)<<5)
	case "kVX":
		return fmt.Sprintf("v%d, v%d, v%d", rd, ra, rb)
	case "kVA":
		return fmt.Sprintf("v%d, v%d, v%d, v%d", rd, ra, rb, bits(w, 6, 5))
	case "kA":
		return fmt.Sprintf("f%d, f%d, f%d, f%d", rd, ra, rb, bits(w, 6, 5))
	}
	return fmt.Sprintf("d%d a%d b%d (0x%04x)", rd, ra, rb, w&0xffff)
}

func main() {
	img, _ := os.ReadFile(os.Args[1])
	base, _ := strconv.ParseUint(os.Args[2], 16, 32)
	start, _ := strconv.ParseUint(os.Args[3], 16, 32)
	end, _ := strconv.ParseUint(os.Args[4], 16, 32)
	fm := forms(os.Args[5])
	for pc := uint32(start); pc < uint32(end); pc += 4 {
		w := binary.BigEndian.Uint32(img[pc-uint32(base):])
		name := lookup(w)
		fmt.Printf("%08x  %08x  %-12s %s\n", pc, w, name, operands(fm[name], w, pc))
	}
}
