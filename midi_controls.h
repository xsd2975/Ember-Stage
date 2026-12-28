// Inside Piano. The manual pp. 68-69 gives controller numbers and packet
// format, but no per-value tables. Keep the software's value conventions
// reversible and the field addresses identical to the panel editor's.
struct MidiFocus {
    int organ = 0, piano = 0, synth = 0, fx = 0;
    bool sectionEdit = false, fxPianoGroup = false, fxSynthGroup = false;
};

struct MidiMap {
    enum Area { program, organ, scanner, drawbarB, piano, perf, voice, effects };
    // Half-open ranges in the Program bitstream. Do not cross into KB Hold,
    // unison, amplifier or vibrato when copying a Synth group.
    struct SynthGroup {
        int button, flag;
        Area area;
        int first, end;
        const char *name;
        int stride() const { return (area == voice ? 48 : 51) * 8; }
        int start(int layer) const { return (area == voice ? 516 : 363) * 8 + layer * stride() + first; }
        int width() const { return end - first; }
        bool contains(int offset, int bits) const { return offset >= first && offset + bits <= end; }
    };
    static constexpr SynthGroup synthGroups[] = {
        {176, 2852, voice, 210, 333, "FILTER GROUP"},
        {195, 2853, perf, 127, 298, "ARP GROUP"},
        {173, 2854, voice, 119, 187, "LFO GROUP"},
    };
    struct Field {
        int group, number;
        Area area;
        int offset, width, limit; // negative limit: signed two's complement
    };
    // group 0 is CC. NRPN is indexed by its parameter MSB and LSB.
    static constexpr Field fields[] = {
        {0, 12, organ, 4, 4, -3}, {2, 16, organ, 9, 3, 5},
        {2, 18, organ, 225, 1, 1}, {2, 19, scanner, 522, 3, 5},
        {2, 20, organ, 224, 1, 1}, {2, 21, organ, 226, 1, 1},
        {2, 22, organ, 227, 1, 1}, {2, 23, organ, 228, 1, 1},
        // A uses the live processor drawbars. B is stored in the Program.
        {0, 16, drawbarB, 32, 4, 8}, {0, 17, drawbarB, 51, 4, 8},
        {0, 18, drawbarB, 70, 4, 8}, {0, 19, drawbarB, 89, 4, 8},
        {0, 20, drawbarB, 108, 4, 8}, {0, 21, drawbarB, 127, 4, 8},
        {0, 22, drawbarB, 146, 4, 8}, {0, 23, drawbarB, 165, 4, 8},
        {0, 24, drawbarB, 184, 4, 8},
        {0, 35, piano, 4, 4, -3}, {2, 40, piano, 57, 2, 3},
        {2, 41, piano, 62, 3, 7}, {2, 42, piano, 59, 2, 3},
        {2, 43, piano, 55, 2, 2}, {2, 44, piano, 52, 2, 3},
        {0, 40, program, 2759, 7, -60}, {0, 41, program, 2790, 7, -60},
        {0, 36, program, 2821, 7, -60}, {0, 44, perf, 54, 4, -3},
        {0, 48, perf, 73, 7, 127}, {3, 16, perf, 69, 2, 2},
        {3, 17, perf, 71, 2, 2}, {3, 19, perf, 64, 3, 5},
        {3, 20, perf, 364, 5, 29}, {0, 45, voice, 340, 6, 50},
        {0, 46, voice, 333, 7, 127}, {0, 52, voice, 63, 7, 127},
        {0, 53, voice, 70, 7, 127}, {0, 56, voice, 17, 7, 127},
        {0, 55, voice, 55, 6, -24}, {0, 47, voice, 48, 7, -50},
        {0, 57, voice, 77, 7, 127}, {3, 33, voice, 115, 1, 1},
        {3, 32, voice, 116, 1, 1}, {0, 59, voice, 213, 7, 127},
        {0, 60, voice, 244, 7, 127}, {3, 49, voice, 277, 2, 3},
        {3, 50, voice, 275, 2, 3}, {3, 51, voice, 210, 3, 5},
        {0, 25, program, 2852, 1, 1}, {0, 49, voice, 310, 7, 127},
        {0, 50, voice, 317, 7, 127}, {0, 51, voice, 324, 7, 127},
        {0, 73, voice, 279, 7, 127}, {3, 64, voice, 331, 1, 1},
        {0, 68, voice, 187, 7, 127}, {0, 69, voice, 194, 7, 127},
        {0, 71, voice, 201, 7, 127}, {3, 56, voice, 208, 2, 3},
        {3, 72, perf, 128, 2, 2}, {0, 74, perf, 167, 7, 127},
        {0, 76, perf, 132, 7, 127}, {3, 74, perf, 163, 2, 3},
        {3, 75, perf, 165, 1, 1}, {0, 77, perf, 127, 1, 1},
        {3, 73, perf, 130, 1, 1}, {0, 79, voice, 125, 7, 127},
        {3, 80, voice, 121, 3, 4}, {3, 81, voice, 119, 2, 3},
        {0, 54, voice, 156, 7, 127}, {3, 18, perf, 298, 2, 3},
        {3, 8, voice, 346, 1, 1}, {3, 2, voice, 11, 6, 60},
        {2, 64, effects, 0, 1, 1}, {2, 65, effects, 64, 4, 11},
        {0, 85, effects, 33, 7, 127}, {0, 86, effects, 2, 7, 127},
        {2, 72, effects, 68, 1, 1}, {2, 73, effects, 131, 4, 11},
        {0, 89, effects, 100, 7, 127}, {0, 90, effects, 69, 7, 127},
        {2, 88, effects, 232, 1, 1}, {0, 93, effects, 293, 7, 127},
        {0, 94, effects, 234, 7, 127}, {0, 95, effects, 328, 7, 127},
        {2, 89, effects, 324, 1, 1}, {2, 91, effects, 325, 1, 1},
        {2, 92, effects, 326, 2, 3}, {0, 29, program, 80, 1, 1},
        {2, 80, effects, 135, 1, 1}, {2, 81, effects, 405, 4, 9},
        {0, 101, effects, 188, 7, 127}, {0, 102, effects, 150, 7, -60},
        {0, 103, effects, 143, 7, -60}, {0, 104, effects, 136, 7, -60},
        {0, 107, effects, 157, 7, 127},
        {2, 104, effects, 363, 1, 1}, {2, 106, effects, 395, 2, 2},
        {0, 113, effects, 364, 7, 127}, {2, 105, effects, 397, 4, 11},
        {0, 30, program, 81, 1, 1}, {2, 96, effects, 223, 1, 1},
        {0, 117, effects, 224, 7, 127}, {2, 97, effects, 231, 1, 1},
        {0, 28, program, 79, 1, 1},
    };
    // Software-only destinations have no factory CC/NRPN. Keep them out
    // of fields so sendMidiEdits never transmits a private group.
    static constexpr Field localFields[] = {
        {4,100,program,514,1,1}, {4,101,program,2855,1,1}, {4,102,voice,84,7,-60},
        {4,103,voice,332,1,1}, {4,104,program,347,1,1}, {4,105,effects,359,4,11},
        {4,106,perf,300,7,127}, {4,107,perf,331,7,127}, {4,108,perf,111,7,127},
        {4,109,voice,117,2,3}
    };
    static const Field *find(int group, int number) {
        if (group == 4)
            for (const auto &field : localFields)
                if (field.number == number) return &field;
        for (const auto &field : fields)
            if (field.group == group && field.number == number)
                return &field;
        return nullptr;
    }
    static int read(const EditState &e, int bit, int width = 1) {
        int v = 0;
        for (int i = bit; i < bit + width; ++i)
            v = 2 * v + (((e.io.base[i / 8] ^ e.io.delta[i / 8]) >> (7 - i % 8)) & 1);
        return v;
    }
    static int bus(MidiFocus f) {
        constexpr int buses[] = {1, 2, 3, 0, 0, 4, 5};
        return buses[jlimit(0, 6, f.fx)];
    }
    static int fxFlag(int offset) {
        return offset < 223 || offset > 400 ? -1 : offset < 232 ? 79 : offset < 363 ? 80 : 81;
    }
    static int fxStart(int index) {
        constexpr int bytes[] = {130, 222, 277, 660, 715, 770};
        return 8 * bytes[index];
    }
    // A field can move with the current focus, organ model or Global flag.
    static Field resolve(Field a, const EditState &e, MidiFocus f) {
        const int org = (68 + 31 * jlimit(0, 1, f.organ)) * 8;
        const int syn = jlimit(0, 2, f.synth);
        switch (a.area) {
        case program: break;
        case drawbarB: a.offset += 99 * 8; break;
        case organ: a.offset += org; break;
        case scanner: {
            // The shared scanner stores three independent selectors.
            int model = read(e, org + 9, 3);
            if (model == 1 || model == 2) {
                a.offset = model == 1 ? 525 : 527;
                a.width = 2;
                a.limit = model == 1 ? 2 : 3;
            }
            break;
        }
        case piano: a.offset += (198 + 12 * jlimit(0, 1, f.piano)) * 8; break;
        case perf: a.offset += (363 + 51 * syn) * 8; break;
        case voice: {
            int base = (516 + 48 * syn) * 8;
            // NRPN 3:2 selects an item within the layer's current category.
            if (a.offset == 11) {
                constexpr int analog[] = {7, 3, 9, 5, 7, 6, 5, 3};
                constexpr int legacy[] = {6, 5, 7, 6, 5, 9, 1, 3};
                constexpr int waves[] = {6, 6, 14, 10, 10};
                int type = read(e, base + 2, 2), cat = read(e, base + 7, 3);
                a.limit = type == 0 ? (e.io.version >= 309 ? analog : legacy)[cat] - 1
                        : type == 1 ? 24 : type == 2 ? 60 : waves[jmin(4, cat)] - 1;
            }
            a.offset += base;
            break;
        }
        case effects: {
            int flag = fxFlag(a.offset);
            a.offset += fxStart(flag >= 0 && read(e, flag) ? 0 : bus(f));
            break;
        }
        }
        return a;
    }
    static int decode(Field a, int v, const EditState &e) {
        if (a.limit < 0) {
            int maxValue = a.width == 4 && !read(e, 40) ? 1 : -a.limit;
            // Octaves and semitones use one step per unit around CC 64.
            int x = a.width < 7 ? v - 64
                    : v < 64 ? -((64 - v) * maxValue + 32) / 64 : ((v - 64) * maxValue + 31) / 63;
            return jlimit(-maxValue, maxValue, x) & ((1 << a.width) - 1);
        }
        if (a.group)
            return jmin(a.limit, v); // zero-based NRPN selectors, including on/off
        return (a.limit * v + 63) / 127;
    }
    static int encode(Field a, const EditState &e) {
        int x = read(e, a.offset, a.width);
        if (a.limit < 0) {
            int sign = 1 << (a.width - 1);
            x = jlimit(a.limit, -a.limit, (x ^ sign) - sign);
            if (a.width < 7)
                return 64 + x;
            int m = -a.limit;
            return x < 0 ? 64 - ((-x * 64 + m / 2) / m) : 64 + ((x * 63 + m / 2) / m);
        }
        if (a.group)
            return jmin(a.limit, x);
        return (127 * jmin(a.limit, x) + a.limit / 2) / a.limit;
    }
    static void copy(EditState &e, int from, int to, int width) {
        if (from != to)
            for (int i = 0; i < width; i += 16) {
                const int n = jmin(16, width - i);
                e.set(to + i, n, read(e, from + i, n));
            }
    }
    static bool linkedFx(int source, int other, MidiFocus f) {
        return source == other || (f.fxPianoGroup && source > 0 && source < 3 && other > 0 && other < 3) ||
               (f.fxSynthGroup && source >= 3 && other >= 3);
    }
    static void linkFx(EditState &e, int flag, MidiFocus f) {
        auto &local = e.localFx[flag - 79];
        const bool entering = !read(e, flag);
        const int source = entering || !local.source ? bus(f) : local.source - 1;
        const int first = flag == 79 ? 223 : flag == 80 ? 232 : 363;
        // Keep the six live copies for the per-layer DSP. Capture each
        // chunk before broadcasting it, including Morph and fine tempo.
        int index = 0;
        auto span = [&](int start, int end) {
            for (int bit = start; bit < end; bit += 8, ++index) {
                const int width = jmin(8, end - bit);
                const int global = read(e, fxStart(entering ? source : 0) + bit, width);
                for (int i = 0; i < 6; ++i) {
                    const int pos = fxStart(i) + bit;
                    auto &saved = local.values[i][index];
                    if (entering)
                        saved = (uint8)read(e, pos, width);
                    if (entering || linkedFx(source, i, f))
                        e.set(pos, width, global);
                    else if (local.source)
                        e.set(pos, width, saved);
                    else if (bit == first)
                        e.set(pos, 1, 0); // already-global import: bypass other layers
                }
            }
        };
        span(first, flag == 79 ? 232 : flag == 80 ? 272 : 401);
        if (flag == 80)
            span(293, 363); // skip reserved bits 272..292
        if (entering)
            local.source = (uint8)(source + 1);
        else
            local = {};
    }
    static void link(EditState &e, int flag, MidiFocus f) {
        for (auto &group : synthGroups)
            if (group.flag == flag && !read(e, flag)) {
                const int from = group.start(jlimit(0, 2, f.synth));
                for (int j = 0; j < 3; ++j)
                    copy(e, from, group.start(j), group.width());
                return;
            }
        if (flag >= 79 && flag <= 81)
            linkFx(e, flag, f);
    }
    static bool write(EditState &e, MidiFocus f, Field source, int v) {
        if (source.area == drawbarB && !f.organ && !f.sectionEdit)
            return false;
        const Field a = resolve(source, e, f);
        const int x = decode(a, v, e);
        bool changed = false;
        auto set = [&](int bit) {
            if (read(e, bit, a.width) != x) {
                e.set(bit, a.width, x);
                changed = true;
            }
        };
        if (a.area == program && a.width == 1 && read(e, a.offset) != x)
            link(e, a.offset, f);
        set(a.offset);
        int offset = source.offset;
        auto layers = [&](int base, int stride, int count) {
            for (int j = 0; j < count; ++j)
                set((base + j * stride) * 8 + offset);
        };
        switch (a.area) {
        case organ: {
            int model = read(e, 68 * 8 + 9, 3);
            bool shared = offset == 224 && (model == 1 || model == 2) && read(e, 99 * 8 + 9, 3) == model;
            if (f.sectionEdit || shared)
                layers(68, 31, 2);
            break;
        }
        case piano:
            if (f.sectionEdit)
                layers(198, 12, 2);
            break;
        case perf:
        case voice: {
            bool linked = f.sectionEdit;
            for (auto &group : synthGroups)
                if (group.area == a.area && group.contains(offset, a.width) && read(e, group.flag))
                    linked = true;
            if (linked)
                layers(a.area == voice ? 516 : 363, a.area == voice ? 48 : 51, 3);
            break;
        }
        case effects: {
            int flag = fxFlag(offset), selected = bus(f);
            bool all = flag >= 0 && read(e, flag);
            for (int j = 0; j < 6; ++j)
                if (all || linkedFx(selected, j, f))
                    set(fxStart(j) + offset);
            break;
        }
        default: break;
        }
        return changed;
    }
};

// p. 42: a single-layer recall leaves sibling sounds intact. If the
// incoming layer disagrees with an active group, release just that group.
// Full-section presets may only include B or C. Populate the dormant
// members from an included layer so later activation stays in sync.
static void applySynthPresetGroups(EditState &next, int target, int mask = 100) {
    const int source = (mask & 4) ? 0 : (mask & 32) ? 1 : 2;
    for (auto &group : MidiMap::synthGroups) {
        if (!MidiMap::read(next, group.flag))
            continue;
        for (int layer = 0; layer < 3; ++layer) {
            if (layer == source)
                continue;
            if (target < 0) {
                MidiMap::copy(next, group.start(source), group.start(layer), group.width());
                continue;
            }
            for (int pos = 0; pos < group.width(); pos += 16) {
                const int n = jmin(16, group.width() - pos);
                if (MidiMap::read(next, group.start(source) + pos, n) !=
                    MidiMap::read(next, group.start(layer) + pos, n)) {
                    next.set(group.flag, 1, 0);
                    break;
                }
            }
        }
    }
}
static bool isMidiEdit(int group, int number) {
    return MidiMap::find(group, number) != nullptr;
}
static bool applyMidiEdit(EditState &e, MidiFocus f, int group, int number, int value) {
    const auto *field = MidiMap::find(group, number);
    return field && isPositiveAndBelow(value, 128) && MidiMap::write(e, f, *field, value);
}
template <class Emit>
static void sendMidiEdits(const EditState &before, const EditState &after, MidiFocus f, Emit emit) {
    for (auto field : MidiMap::fields) {
        if (field.area == MidiMap::drawbarB && f.organ != 1)
            continue;
        auto a = MidiMap::resolve(field, before, f), b = MidiMap::resolve(field, after, f);
        int v = MidiMap::encode(b, after);
        if (v != MidiMap::encode(a, before))
            emit(field.group, field.number, v);
    }
}
