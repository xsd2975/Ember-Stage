// Included inside Piano. Combinations and imported v1 sessions only build
// Program requests. They use the same loader and audio path as .ns4p files.
static void setSplit(EditState &e, int split, int fade) {
    e.set(40, 4, split ? 10 : 0); // enable only the middle boundary
    if (split) {
        e.set(48, 4, split - 1);
        e.set(58, 2, fade);
        e.set(198 * 8, 4, 10);     // Piano A high
        e.set(210 * 8, 4, 0);      // Piano B low
        e.set(363 * 8 + 50, 4, 0); // Synth A low
        e.set(68 * 8, 4, 5);       // Organ A full
    }
}
void selectPreset(int index) {
    if (index < 0 || index >= comboCount)
        return;
    EditState next;
    ProgramPanel saved;
    String path;
    {
        std::lock_guard l(mutex);
        if (!artist || programRequest.isNotEmpty())
            return;
        next = desired;
        saved = capture(panel);
        path = programPath;
    }
    static constexpr uint8 masks[] = {1, 3, 5, 8, 13, 4};
    auto mask = masks[index];
    saved.masks[saved.scene] = mask;
    next.io.force |= mask;
    for (int i = 0; i < 4; ++i)
        if ((mask & (1 << i)) && !saved.levels[i])
            saved.levels[i] = 88;
    for (int i = 0; i < 2; ++i) {
        if (!(mask & (1 << i)) || saved.kinds[i] || next.paths[i].isNotEmpty() || isInit(File(path)))
            continue;
        // An unused piano in a factory program can have no indexed model.
        int other = 1 - i;
        String source =
            next.paths[other].isNotEmpty() ? next.paths[other] : String::fromUTF8(next.io.names[other]);
        if (source.isEmpty() && hasInit())
            source = whiteBank().getFullPathName();
        next.paths[i] = source;
    }
    if (mask & 4) {
        auto defaultSample = libraryPaths().sample;
        if (next.paths[2].isEmpty() && saved.kinds[2] != 8 && defaultSample != File{})
            next.paths[2] = defaultSample.getFullPathName();
        next.set(363 * 8, 1, 0);
        next.set(363 * 8 + 80, 1, 0);
    }
    setSplit(next, index == 4 ? 5 : 0, 0);
    if (index == 3) {
        next.set(68 * 8 + 9, 3, 0);
        next.set(68 * 8 + 12, 1, 1);
        for (int i = 0; i < 9; ++i) {
            saved.bars[i] = i < 3 ? 8 : 0;
            next.set(68 * 8 + 32 + i * 19, 4, saved.bars[i]);
        }
        saved.rotary = 1;
        saved.drive = 20;
    }
    openArtist(File(path), &saved, next, combinations[index], index);
}

// Read-only migration of the former four-slot session into the synthetic
// Program. Delta bits below are relative to the fixed init_data() defaults.
void restoreLegacy(const XmlElement &xml, bool hardReset = false, String source = {}) {
    auto value = [&](String key, int fallback, int maxValue) {
        return jlimit(0, maxValue, xml.getIntAttribute(key, fallback));
    };
    ProgramPanel saved{};
    saved.scene = value("scene", 0, 1);
    saved.masks[0] = value("first", 1, 15);
    saved.masks[1] = value("second", 3, 15);
    saved.rotary = value("rotary", 1, 2);
    saved.drive = value("drive", 20, 127);
    for (int i = 0; i < 7; ++i) {
        static constexpr const char *keys[] = {"levelA", "levelB", "levelS", "levelO"};
        static constexpr int defaults[] = {100, 65, 70, 65};
        saved.levels[i] = i < 4 ? (value(keys[i], defaults[i], 100) * 127 + 50) / 100 : 88;
    }
    EditState e;
    em_init_base(e.io.base);
    auto lib = libraryPaths();
    e.paths[0] = lib.resolve(xml.getStringAttribute("file"));
    e.paths[1] = lib.resolve(xml.getStringAttribute("fileB"));
    e.paths[2] = lib.resolve(xml.getStringAttribute("fileS"));
    if (e.paths[2] == "@empty") {
        e.paths[2].clear();
        for (auto &m : saved.masks)
            m &= ~4;
    } else {
        e.set(363 * 8, 1, 0); // flip the Init oscillator from Analog to Sample
        static constexpr int modes[] = {0, 1, 3};
        e.set(516 * 8 + 117, 2, modes[value("sampleMode", 0, 2)]);
        e.set(516 * 8 + 347, 1, xml.getBoolAttribute("oneShot"));
    }
    e.io.force = saved.masks[0] | saved.masks[1] | (xml.getStringAttribute("fileS") == "@empty" ? 0 : 4);
    for (int i = 0; i < 3; ++i)
        if (e.paths[i].isNotEmpty())
            e.io.force |= 1 << i;
    e.set(198 * 8 + 53, 1, xml.getBoolAttribute("pedalA", true));
    e.set(210 * 8 + 53, 1, xml.getBoolAttribute("pedalB", true));
    for (int i = 0; i < 9; ++i) {
        int initial = i < 3 ? 8 : 0;
        saved.bars[i] = value("bar" + String(i), initial, 8);
        e.set(68 * 8 + 32 + 19 * i, 4, saved.bars[i]);
    }
    setSplit(e, value("split", 0, 11), value("fade", 0, 2));
    openArtist(tineProgram(), &saved, e, xml.getStringAttribute("preset", "Imported Program"),
               jlimit(-1, comboCount - 1, xml.getIntAttribute("presetIndex", -1)), hardReset, -1, -1, -1, source);
}
