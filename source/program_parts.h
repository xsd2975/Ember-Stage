// Shared by the browser and headless MIDI loader. Manual pp. 41–43, 56.
static constexpr int partCapacity(int section) { return section == 2 ? 512 : 128; }
static constexpr int partMask(int section) { return section == 0 ? 24 : section == 1 ? 3 : 100; }
static constexpr int partFileLimit = 8 * 1024 * 1024;
static constexpr int layerBits[] = {198 * 8, 210 * 8, 363 * 8, 68 * 8, 99 * 8, 414 * 8, 465 * 8};
static constexpr int levelsAt[] = {1486, 1517, 2666, 406, 437, 2697, 2728};
static constexpr int sectionParts[3][3] = {{3, 4, -1}, {0, 1, -1}, {2, 5, 6}};
static constexpr int partBus[7] = {1, 2, 3, 0, 0, 4, 5};
static constexpr const char *sectionTitle[] = {"Organ", "Piano", "Synth"};
struct LayerPatch {
    EditState body;
    int mask = 0;
    String name, category;
    int get(int bit, int n = 1) const {
        int v = 0;
        for (int i = bit; i < bit + n; ++i)
            v = (v << 1) | ((body.io.delta[i / 8] >> (7 - i % 8)) & 1);
        return v;
    }
};
static File layerFile(int section) {
    auto file = bankFile();
    return file.getSiblingFile(file.getFileNameWithoutExtension() + " - " + sectionTitle[section] + ".xml");
}
static bool readLayerBank(int section, std::vector<LayerPatch> &slots, String &stamp) {
    auto file = layerFile(section);
    slots.clear();
    slots.resize(partCapacity(section));
    stamp.clear();
    if (!file.existsAsFile())
        return true;
    auto xml = file.getSize() <= partFileLimit ? XmlDocument::parse(file) : nullptr;
    if (!xml || !xml->hasTagName("EmberSection") || xml->getIntAttribute("format") != 1 ||
        xml->getIntAttribute("section", -1) != section ||
        (stamp = xml->getStringAttribute("revision")).isEmpty())
        return false;
    for (auto *node : xml->getChildIterator()) {
        int k = node->getIntAttribute("slot", -1);
        if (!node->hasTagName("Preset") || !isPositiveAndBelow(k, partCapacity(section)) || slots[k].mask)
            return false;
        auto &s = slots[k];
        s.name = node->getStringAttribute("name");
        s.category = node->getStringAttribute("category");
        s.mask = node->getIntAttribute("mask");
        MemoryBlock raw;
        raw.loadFromHexString(node->getStringAttribute("body"));
        if (!s.mask || (s.mask & ~partMask(section)) || s.name.isEmpty() || raw.getSize() != 824 ||
            s.category.isEmpty())
            return false;
        std::memcpy(s.body.io.delta, raw.getData(), 824);
        s.body.organOptions = (uint8)(node->getIntAttribute("organ") & 63);
        s.body.ext.restore(*node);
        for (int i = 0; i < 7; ++i)
            if (s.mask & (1 << i))
                s.body.paths[i] = node->getStringAttribute("source" + String(i));
    }
    return true;
}
// Build a candidate without touching the sounding edit. The processor's normal
// background preparation publishes it only after every sample is available.
bool mergePart(const File &program, int section, int target, const LayerPatch &s, EditState &next,
               ProgramPanel &now) {
    if (!s.mask || (target >= 0 && std::popcount((unsigned)s.mask) != 1))
        return false;

    auto copy = [&](int from, int to, int end) {
        for (int b = 0; b < end; b += 16) {
            int width = jmin(16, end - b);
            next.set(to + b, width, s.get(from + b, width));
        }
    };
    if (target < 0) {
        int mask = partMask(section);
        now.masks[now.scene] = (uint8)((now.masks[now.scene] & ~mask) | s.mask);
        now.masks[1 - now.scene] &= (uint8)~mask;
    } else
        now.masks[now.scene] |= (uint8)(1 << target);
    for (int i = 0; i < 7; ++i) {
        if (!(s.mask & (1 << i)))
            continue;
        int j = target < 0 ? i : target;
        int zone = layerBits[j] + (section == 2 ? 50 : 0);
        int oldZone = MidiMap::read(next, zone, 4);
        copy(layerBits[i], layerBits[j], section == 0 ? 229 : section == 1 ? 65 : 369);
        next.set(zone, 4, oldZone); // destination split stays intact
        copy(levelsAt[i], levelsAt[j], 31);
        now.levels[j] = (uint8)s.get(levelsAt[i], 7);
        if (section == 2) {
            int a = partBus[i] - 3, b = partBus[j] - 3;
            copy((516 + 48 * a) * 8, (516 + 48 * b) * 8, 348);
            copy(2759 + 31 * a, 2759 + 31 * b, 31);
            next.ext.layers[b] = s.body.ext.layers[a];
        }
        int from = MidiMap::fxStart(partBus[i]), to = MidiMap::fxStart(partBus[j]);
        for (auto span : {std::pair{0, 219}, {223, 232}, {232, 272}, {293, 363}, {363, 401}, {405, 409}})
            if (int flag = MidiMap::fxFlag(span.first); flag < 0 || !MidiMap::read(next, flag))
                copy(from + span.first, to + span.first, span.second - span.first);
        bool sample = section == 1 || (section == 2 && !s.get(layerBits[i]) && !s.get(layerBits[i] + 80));
        next.paths[j] = sample ? libraryPaths().resolve(s.body.paths[i]) : String{};
        if (sample) {
            auto path = next.paths[j];
            if (path.isEmpty()) {
                if (section == 1 ? program != tineProgram() : !isInit(program))
                    return false;
            } else if (!File::isAbsolutePath(path) || !File(path).existsAsFile() ||
                       !File(path).hasFileExtension(section == 1 ? "npno" : "nsmp;nsmp3;nsmp4"))
                return false;
        }
        next.io.force |= (uint8)(1 << j);
    }
    if (!section) {
        for (auto bit : {468, 472, 514, 515})
            copy(bit, bit, 1);
        copy(484, 484, 7);
        copy(508, 508, 3);
        copy(522, 522, 7);
        next.organOptions = s.body.organOptions;
        if ((next.organOptions & 3) == 0 || (next.organOptions & 3) == 3)
            next.set(512, 1, (next.organOptions & 3) == 3);
        now.rotary = (uint8)(s.get(472) ? 1 + s.get(515) : 0);
        now.drive = (uint8)s.get(484, 7);
        if (s.mask & 8)
            for (int j = 0; j < 9; ++j)
                now.bars[j] = (uint8)jmin(8, s.get(68 * 8 + 32 + 19 * j, 4));
    } else if (section == 2 && target < 0)
        copy(2852, 2852, 3);
    if (section == 2)
        applySynthPresetGroups(next, target, s.mask);
    return true;
}

struct PartRequest {
    int slot = -1, scene = 0, loaded = 0;
    ProgramPanel target{};
};
using PartRequests = std::array<PartRequest, 3>;
PartRequests partRequests{};
// Called outside the audio and processor locks. An empty or unreadable slot
// changes nothing, including the other sections requested in this block.
void prepareParts(PartRequests &requests, EditState &job, const File &path) {
    for (int sec = 0; sec < 3; ++sec) {
        auto &r = requests[sec];
        if (r.slot < 0)
            continue;
        std::vector<LayerPatch> bank;
        String stamp;
        if (!readLayerBank(sec, bank, stamp) || !bank[r.slot].mask)
            continue;
        auto trial = job;
        if (mergePart(path, sec, -1, bank[r.slot], trial, r.target)) {
            job = std::move(trial);
            r.loaded = bank[r.slot].mask;
        }
    }
}
// Publish panel state only after successful decoding. Never activate an
// inactive section on MIDI recall. Remember its layers for the next On.
void finishParts(const PartRequests &requests) {
    for (int sec = 0; sec < 3; ++sec) {
        auto &r = requests[sec];
        if (!r.loaded)
            continue;
        int mask = partMask(sec);
        int s = r.scene;
        rememberedMask[s][sec] = r.loaded;
        rememberedMask[1 - s][sec] = 0;
        int current = layers[s].load();
        if (current & mask)
            layers[s] = (current & ~mask) | r.loaded;
        layers[1 - s].fetch_and(~mask);
        for (int i = 0; i < 7; ++i)
            if (r.loaded & (1 << i)) {
                panel.levels[i] = r.target.levels[i];
                level(i) = (panel.levels[i] * 100 + 63) / 127;
            }
        if (sec == 0) {
            if (r.loaded & 8)
                for (int j = 0; j < 9; ++j)
                    bars[j] = r.target.bars[j];
            rotary = r.target.rotary;
            drive = r.target.drive;
            bypassFast = MidiMap::read(applied, 515) != 0;
        }
        int first = std::countr_zero((unsigned)sectionBits(sec, r.loaded));
        focusIndex[s][sec] = first;
        if (s == scene)
            focusFromMidi(sec, first, false);
        // Do not echo remotely loaded controls into Global Out.
        snapshotMidiPanel();
    }
}
