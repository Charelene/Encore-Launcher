// Prepares an Xbox 360 XEX memory image imported as raw binary (BinaryLoader, base = the XEX image base,
// PowerPC:BE:64:A2ALT-32addr): one memory block per PE section with its permissions, a function at every
// .pdata entry, and the import thunks / variables named from a TSV (address, type, lib, ordinal, name),
// as avdump's `imports` writes it. Run as -preScript so auto-analysis starts from these functions.
//
// The .pdata layout (BeginAddress, then PrologLength:8 FunctionLength:22 Flags:2, big-endian) and the XEX
// import record words (type << 24 | lib << 16 | ordinal) are as Xenia (xenia-project/xenia, BSD-3-Clause)
// and zeroKilo's XEXLoaderWV (Apache-2.0) read them.
//@category Encore

import ghidra.app.cmd.function.CreateFunctionCmd;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressSet;
import ghidra.program.model.listing.Function;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.SourceType;

import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.List;

public class XexSetup extends GhidraScript {

    private int le16(Address a) throws Exception {
        return (getByte(a) & 0xff) | (getByte(a.add(1)) & 0xff) << 8;
    }

    private long le32(Address a) throws Exception {
        return (le16(a) & 0xffffL) | ((long) le16(a.add(2)) & 0xffffL) << 16;
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        // The discovered-noreturn analyzer marks short tail-call stubs as never returning, which cuts the code
        // after every call to them (seen on AvatarEditor.xex: 8-byte `b` stubs flagged noreturn).
        setAnalysisOption(currentProgram, "Non-Returning Functions - Discovered", "false");
        Memory mem = currentProgram.getMemory();
        // A raw import reports image base 0; the block itself starts at the base given with -loader-baseAddr.
        // (setImageBase would relocate the block by that amount, so the image base is left alone.)
        Address base = mem.getMinAddress();
        long pe = le32(base.add(0x3c));
        Address peA = base.add(pe);
        int nsec = le16(peA.add(6));
        int optSize = le16(peA.add(20));
        Address sec = peA.add(24 + optSize);
        long pdataRva = le32(peA.add(24 + 96 + 8 * 3));
        long pdataSize = le32(peA.add(24 + 96 + 8 * 3 + 4));

        // Split the single raw block at each section start and name / protect the pieces.
        for (int i = 0; i < nsec; i++) {
            Address s = sec.add(40L * i);
            StringBuilder name = new StringBuilder();
            for (int j = 0; j < 8; j++) {
                int c = getByte(s.add(j)) & 0xff;
                if (c == 0) break;
                name.append((char) c);
            }
            long va = le32(s.add(12));
            long ch = le32(s.add(36));
            Address start = base.add(va);
            MemoryBlock b = mem.getBlock(start);
            if (b == null) continue;
            if (!b.getStart().equals(start)) {
                mem.split(b, start);
                b = mem.getBlock(start);
            }
            b.setName(name.toString());
            b.setRead(true);
            b.setWrite((ch & 0x80000000L) != 0);
            b.setExecute((ch & 0x20000000L) != 0);
        }
        MemoryBlock first = mem.getBlock(base);
        if (first != null && first.getStart().equals(base) && !first.getName().startsWith(".")) {
            first.setName("headers");
        }

        // A function at every .pdata entry.
        int made = 0;
        Address p = base.add(pdataRva);
        long n = pdataSize / 8;
        for (long i = 0; i < n; i++) {
            long begin = getInt(p.add(i * 8)) & 0xffffffffL;
            long packed = getInt(p.add(i * 8 + 4)) & 0xffffffffL;
            long len = ((packed >>> 8) & 0x3fffff) * 4;
            if (begin == 0 || len == 0) continue;
            Address a = toAddr(begin);
            if (getFunctionAt(a) != null) continue;
            disassemble(a);
            CreateFunctionCmd cmd = new CreateFunctionCmd(null, a, new AddressSet(a, a.add(len - 1)), SourceType.IMPORTED);
            if (cmd.applyTo(currentProgram)) made++;
        }
        println("XexSetup: " + made + " functions from .pdata (" + n + " entries)");

        // Import names.
        if (args.length > 0) {
            List<String> lines = Files.readAllLines(Paths.get(args[0]));
            int named = 0;
            for (String line : lines) {
                String[] f = line.split("\t");
                if (f.length < 5) continue;
                Address a = toAddr(Long.parseLong(f[0].substring(2), 16));
                String nm = f[4];
                if (f[1].equals("1")) {
                    // The thunk's first two words are the import record until the loader patches them; a blr in
                    // the first lets Ghidra treat it as a callable leaf with the import's name.
                    clearListing(a, a.add(15));
                    setBytes(a, new byte[] {0x4e, (byte) 0x80, 0x00, 0x20});
                    disassemble(a);
                    Function fn = getFunctionAt(a);
                    if (fn == null) fn = createFunction(a, nm);
                    else fn.setName(nm, SourceType.IMPORTED);
                    if (fn != null) {
                        java.util.List<ghidra.program.model.listing.Variable> ps = new java.util.ArrayList<>();
                        for (int k = 1; k <= 6; k++) {
                            ps.add(new ghidra.program.model.listing.ParameterImpl("p" + k,
                                ghidra.program.model.data.Undefined4DataType.dataType, currentProgram));
                        }
                        fn.replaceParameters(ps, Function.FunctionUpdateType.DYNAMIC_STORAGE_ALL_PARAMS, true, SourceType.IMPORTED);
                        fn.setReturnType(ghidra.program.model.data.Undefined4DataType.dataType, SourceType.IMPORTED);
                    }
                } else {
                    createLabel(a, "__imp_" + nm, true, SourceType.IMPORTED);
                }
                named++;
            }
            println("XexSetup: " + named + " import records named");
        }
    }
}
