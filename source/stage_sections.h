// Face helpers for the Organ, Rotary Speaker and Piano sections. See Stage 4
// manual pp. 18-26, 53. Addresses are MSB-first bits in the Program body.
static int organBits(int layer) {
    return (layer ? 99 : 68) * 8;
}
bool drawbarPreset() const {
    return editRead(organBits(orgLayer) + 12, 1);
}
int drawbarPattern(int value) const {
    if (!drawbarPreset())
        return 0;
    // Farfisa lights 1-4 for Off and 5-8 for On. Match the switch
    // threshold used by the register decoder and by organ.rs.
    if (editRead(organBits(orgLayer) + 9, 3) == 2)
        return value >= 4 ? 0xf0 : 0x0f;
    return (1 << value) - 1;
}
bool polyPercussion(int layer) const {
    return (edit.organOptions & (1 << layer)) != 0;
}
void setPolyPercussion(bool on) {
    constexpr int mask = 3; // Poly belongs to the Program, even in single-layer edit.
    int next = on ? edit.organOptions | mask : edit.organOptions & ~mask;
    if (next != edit.organOptions) {
        remember();
        edit.set(512, 1, on);
        edit.organOptions = (uint8)next;
    }
}
struct Registration {
    int bars[9]{};
    int switches = 0;
};
Registration organMemory[2];
void resetSections() {
    for (int layer = 0; layer < 2; ++layer) {
        int base = organBits(layer);
        for (int j = 0; j < 9; ++j)
            organMemory[layer].bars[j] = jmin(8, editRead(base + 32 + j * 19, 4));
        organMemory[layer].switches = editRead(base + 224, 5);
    }
}
void organPreset() {
    // Live uses the visible drawbars. Keep a registration per manual so
    // the player can return to it, or replace it with Shift + Sync.
    auto &memory = organMemory[orgLayer];
    int base = organBits(orgLayer);
    if (shifted || drawbarPreset()) {
        for (int j = 0; j < 9; ++j)
            memory.bars[j] = barRead(j);
        memory.switches = editRead(base + 224, 5);
    } else {
        for (int j = 0; j < 9; ++j)
            barWrite(j, memory.bars[j]);
        editWrite(base + 224, 5, memory.switches);
    }
    if (!shifted)
        editWrite(base + 12, 1, !drawbarPreset());
    flash(orgLayer ? "Organ B" : "Organ A", shifted ? "Synced" : drawbarPreset() ? "Preset" : "Drawbar Live");
}
void rotorAction(int id) {
    if (id == 101 && assignMorph >= 0 && !shifted) {
        remember();
        int mask = 8 << assignMorph;
        edit.organOptions ^= mask;
        return flash("Rotary Speed Morph", morphSources[assignMorph], (edit.organOptions & mask) ? "On" : "Off");
    }
    if (id == 99 && shifted) {
        remember();
        edit.organOptions ^= 4;
        flash("Close Mic", (edit.organOptions & 4) ? "On" : "Off", "Rotary Speaker");
        return;
    }
    if (id == 100) {
        if (shifted) {
            int angle = (editRead(508, 3) + 1) % 8;
            editWrite(508, 3, angle);
            flash("Rotor Stop Angle", angle ? "Position " + String(angle) : String("Free"));
        } else {
            bool stop = !editRead(514, 1);
            editWrite(514, 1, stop);
            flash("Rotor Stop Mode", stop ? "On" : "Off", stop ? "Select Slow to stop" : "Slow / Fast");
        }
        return;
    }
    bool enabled = p.rotary.load() != 0;
    bool fast = enabled ? p.rotary.load() == 2 : p.bypassFast.load();
    if (id == 99)
        enabled = !enabled;
    else
        fast = !fast;
    editWrite(472, 1, enabled);
    editWrite(515, 1, fast);
    p.bypassFast = fast;
    automate(Piano::rotaryParam, enabled ? (fast ? 2 : 1) : 0);
    flash("Rotary Speaker",
          !enabled && id == 99 ? "Off"
          : fast               ? "Fast"
          : editRead(514, 1)   ? "Stop"
                               : "Slow",
          enabled ? "Organ routed" : "Organ bypass");
}

// The seven-bit field holds three separate selectors, not one six-way index.
static int scannerType(int model, int raw) {
    if (model == 1)
        return jmin(2, (raw >> 2) & 3) * 2;
    if (model == 2) {
        constexpr int farf[] = {0, 2, 4, 5};
        return farf[raw & 3];
    }
    return jmin(5, raw >> 4);
}
void organAction(int id) {
    const int base = organBits(orgLayer);
    const int model = editRead(base + 9, 3);
    const char *layer = orgLayer ? "Organ B" : "Organ A";
    if (id == 107) {
        organPreset();
    } else if (id == 110) {
        static constexpr const char *models[] = {"B3", "Vox", "Farfisa", "Pipe 1", "Pipe 2", "B3 Bass"};
        int next = (model + 1) % 6;
        editWrite(base + 9, 3, next);
        flash("Organ Model", models[next], layer);
    } else if (id == 111) {
        if (model == 3 || model == 4) {
            flash("Pipe Detune", editRead(base + 224, 1) ? "On" : "Off", "Use Vib / Chorus On");
            return;
        }
        int raw = editRead(522, 7);
        if (model == 1)
            raw = (raw & ~12) | (((scannerType(model, raw) / 2 + 1) % 3) << 2);
        else if (model == 2)
            raw = (raw & ~3) | ((raw + 1) & 3);
        else
            raw = (raw & 15) | (((scannerType(model, raw) + 1) % 6) << 4);
        editWrite(522, 7, raw);
        static constexpr const char *types[] = {"V1", "C1", "V2", "C2", "V3", "C3"};
        flash("Vib / Chorus", types[scannerType(model, raw)], layer);
    } else if (id == 112) {
        bool on = !editRead(base + 224, 1);
        editWrite(base + 224, 1, on);
        int other = organBits(1 - orgLayer);
        if ((model == 1 || model == 2) && editRead(other + 9, 3) == model)
            editWrite(other + 224, 1, on);
        flash(model == 3 || model == 4 ? "Pipe Detune" : "Vib / Chorus", on ? "On" : "Off", layer);
    } else if (id >= 113 && id <= 116) {
        if (model != 0) {
            flash("Percussion", "B3 only", layer);
            return;
        }
        if (shifted && id == 113) {
            setPolyPercussion(!polyPercussion(orgLayer));
            flash("Poly Percussion", polyPercussion(orgLayer) ? "On" : "Off", "Organ A + B");
            return;
        }
        static constexpr const char *names[] = {"Perc Volume", "Perc Decay", "Perc Harmonic", "Percussion"};
        static constexpr const char *off[] = {"Normal", "Slow", "Second", "Off"};
        static constexpr const char *on[] = {"Soft", "Fast", "Third", "On"};
        int i = id - 113, bit = base + 228 - i;
        bool enabled = !editRead(bit, 1);
        editWrite(bit, 1, enabled);
        flash(names[i], enabled ? on[i] : off[i], layer);
    }
}

// The worker returns the decoded bank's class and available recordings.
// Only browse actions inspect the header of a not-yet-loaded piano.
static int pianoType(int kind) {
    switch (kind) {
    case 1:
    case 5:
        return 0;
    case 6:
        return 1;
    case 2:
    case 3:
        return 2;
    case 4:
    case 7:
        return 3;
    case 14:
    case 15:
        return 4;
    default:
        return 5;
    }
}
static int pianoKindOf(const File &file) {
    FileInputStream stream(indexedFile(file) ? file.getSiblingFile(file.getFileName() + ".header") : file);
    uint8 header[80]{};
    if (stream.read(header, 80) != 80 || std::memcmp(header, "CBIN", 4) != 0)
        return -1;
    const int base = header[4] ? 44 : 24;
    return std::memcmp(header + base, "CNSP", 4) ? -1 : header[base + 0x18];
}
static int pianoTypeOf(const File &file) {
    int kind = pianoKindOf(file);
    return kind < 0 ? -1 : pianoType(kind);
}
struct PianoMeta {
    int kind = -1, type = -1, version = 0;
    bool v6 = false, resonance = false;
};
PianoMeta pianoMeta(int ui) const {
    auto info = edit.io.pianos[ui];
    if (!(info.flags & 1))
        return {};
    return {info.kind, pianoType(info.kind), info.version, bool(info.flags & 2), bool(info.flags & 4)};
}
void pianoAction(int id, int delta) {
    if (id == 127) {
        if (!shifted && pianoMeta(pnoLayer).kind == 4) {
            const int variation = layerBits[pnoLayer] + 18;
            int model = editRead(variation, 2) + delta;
            // Treat the four pickup positions as adjacent models on the dial.
            if (model < 0 || model > 3)
                return cycleSound(pnoLayer, model < 0 ? model : model - 3);
            static constexpr const char *pickup[] = {"Neck", "Bridge", "In phase", "Out of phase"};
            writeField(variation, 2, model);
            return flash("CLAV MODEL " + String::charToString('A' + model), pickup[model],
                         pnoLayer ? "Piano B" : "Piano A");
        }
        if (shifted && !delta)
            pickSound(pnoLayer);
        else if (!shifted && delta)
            cycleSound(pnoLayer, delta);
        else if (!shifted)
            flash("Piano Select", soundName(pnoLayer), "Shift for list");
        return;
    }
    if (id == 126 && !shifted) {
        cyclePianoType(pnoLayer);
        return;
    }
    int base = (pnoLayer ? 210 : 198) * 8;
    const char *layer = pnoLayer ? "Piano B" : "Piano A";
    File file = pianoFile(pnoLayer);
    auto meta = pianoMeta(pnoLayer);
    if (id == 126) {
        if (file == File{} && p.artistPanel().kinds[pnoLayer] == 7)
            flash("Piano Info", soundName(pnoLayer), "Built-in");
        else if (meta.type < 0)
            flash("Piano Info", "Piano not found", layer);
        else
            flash("Piano Info", file.getFileNameWithoutExtension(),
                  "v" + String(meta.version / 100., 2) + "   " + String(librarySize(file)) + " bytes");
    } else if (id == 122) {
        if (shifted) {
            if (meta.type < 0 || meta.type > 2)
                return flash("Pedal Noise", "Unavailable", layer);
            bool on = !editRead(base + 54, 1);
            editWrite(base + 54, 1, on);
            flash("Pedal Noise", on ? "On" : "Off", layer);
            return;
        }
        if (meta.type < 0 || meta.type == 3) {
            flash("Acoustics", "Unavailable", layer);
            return;
        }
        // Off, String Res, Soft Release, both. Only offer String Res when
        // the engine can actually select a recorded resonance stroke.
        int flags = editRead(base + 52, 2);
        flags = meta.resonance ? (flags + 1) % 4 : (flags & 2) ^ 2;
        editWrite(base + 52, 2, flags);
        static constexpr const char *modes[] = {"Off", "String Res", "Soft Release", "Soft + String Res"};
        flash("Acoustics", modes[flags], meta.resonance ? layer : "No pedal-down samples");
    } else if (id == 123 || id == 124 || id == 125) {
        if (id == 125 && (!meta.v6 || meta.kind == 7)) {
            flash("Dyn Comp", "Unavailable", "Requires compatible v6");
            return;
        }
        int bit = base + (id == 123 ? 57 : id == 124 ? 55 : 59);
        int n = (editRead(bit, 2) + 1) % (id == 124 ? 3 : 4);
        editWrite(bit, 2, n);
        static constexpr const char *touch[] = {"Heavy", "Medium", "Light"};
        flash(id == 123   ? "Unison"
              : id == 124 ? "KB Touch"
                          : "Dyn Comp",
              id == 124 ? String(touch[n])
              : n       ? String(n)
                        : String("Off"),
              layer);
    } else if (id == 128) {
        static constexpr const char *regular[] = {"Normal", "Soft", "Mid", "Bright", "Dyno 1", "Dyno 2"};
        static constexpr const char *clav[] = {"Normal",
                                               "Soft",
                                               "Treble",
                                               "Soft + Treble",
                                               "Brilliant",
                                               "Soft + Brilliant",
                                               "Treble + Brilliant",
                                               "All"};
        int count = meta.kind == 4 ? 8 : (meta.type == 2 && meta.v6) ? 6 : 4;
        int n = (editRead(base + 62, 3) + 1) % count;
        editWrite(base + 62, 3, n);
        flash("Timbre", meta.kind == 4 ? clav[n] : regular[n], layer);
    }
}
void sectionAction(int id, int delta) {
    if (delta && id != 127)
        return;
    if (id == 108 || id == 109 || id == 129 || id == 130) {
        int ui = id < 110 ? 3 + orgLayer : pnoLayer;
        if (shifted)
            zoneMenu(ui);
        else
            octave(ui, id == 108 || id == 129 ? -1 : 1);
    } else if (id >= 99 && id <= 101)
        rotorAction(id);
    else if (id >= 107 && id <= 116)
        organAction(id);
    else if (id >= 122 && id <= 128)
        pianoAction(id, delta);
}

void paintSections(Graphics &g) {
    auto lamp = [&](int x, int y, bool on) {
        if (on)
            led(g, float(x), float(y), red);
    };
    auto triangle = [&](float x, float y, float dx, float dy, bool lit) {
        Path shape;
        shape.addTriangle(x + dx, y + dy, x - dx - dy, y - dy + dx, x - dx + dy, y - dy - dx);
        g.setColour(Colour(lit ? 0xffff7859 : 0xff3a3635));
        g.fillPath(shape);
    };
    auto selector = [&](float x, float y, int value) {
        g.setColour(Colour(0xff504947));
        g.fillRect(x - 15.f, y - 32.f, 30.f, 64.f);
        for (int i = 0; i < 6; ++i) {
            int side = i < 3 ? -1 : 1;
            triangle(x + side * 8.f, y + (i < 3 ? 1 - i : i - 4) * 23.f, side * 5.f, 0, i == value);
        }
    };
    const int base = organBits(orgLayer);
    const int model = editRead(base + 9, 3);
    const int scanner = scannerType(model, editRead(522, 7));
    lamp(1217, 681, edit.organOptions & 4);
    lamp(1217, 717, editRead(514, 1));
    if (edit.organOptions & 56)
        led(g, 1221, 890, green);
    lamp(1392, 719, drawbarPreset());
    selector(1626, 418, model);
    g.setColour(Colour(0xff504947));
    g.fillRect(1831, 393, 68, 32);
    for (int i = 0; i < 6; ++i) {
        int side = i < 3 ? 1 : -1;
        triangle(1865.f + (i < 3 ? 1 - i : i - 4) * 23, 409 + side * 6.f, 0, side * 4.f,
                 model != 3 && model != 4 && scanner == i);
    }
    lamp(1772, 500, editRead(base + 224, 1));
    if (model == 0) {
        lamp(1965, 456, polyPercussion(orgLayer));
        lamp(1965, 382, editRead(base + 228, 1));
        lamp(2055, 382, editRead(base + 227, 1));
        lamp(2145, 382, editRead(base + 226, 1));
        lamp(2125, 500, editRead(base + 225, 1));
    }
    const int piano = (pnoLayer ? 210 : 198) * 8;
    auto meta = pianoMeta(pnoLayer);
    const int type = meta.type >= 0 ? meta.type : editRead(piano + 10, 3);
    selector(2578, 662, type);
    lamp(2493, 365, meta.type >= 0 && type != 3 && editRead(piano + 52, 1));
    lamp(2493, 464, meta.type >= 0 && meta.type <= 2 && editRead(piano + 54, 1));
    lamp(2493, 389, meta.resonance && editRead(piano + 53, 1));
    auto pair = [&](int x, int y, int n) {
        lamp(x, y, n & 2);
        lamp(x, y + 23, n & 1);
    };
    pair(2627, 366, editRead(piano + 57, 2));
    pair(2529, 511, 1 + jmin(2, editRead(piano + 55, 2)));
    pair(2627, 511, meta.v6 && meta.kind != 7 ? editRead(piano + 59, 2) : 0);
    const int timbre = editRead(piano + 62, 3);
    constexpr int timbreMask[] = {0, 1, 2, 4, 6, 3, 0, 0};
    int mask = meta.kind == 4 ? timbre : timbreMask[timbre % (type == 2 && meta.v6 ? 6 : 4)];
    lamp(2395, 723, mask & 4);
    lamp(2395, 746, mask & 2);
    lamp(2395, 770, mask & 1);
}
