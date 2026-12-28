// Included in Piano. Channel 0 = Off, 17 = the legacy Omni input.
// Global In/Out modes use bit 0 for send and bit 1 for receive.
std::atomic<int> globalChannel{17}, auxChannel{16}, layerChannels[7]{}, sectionChannels{0};
std::atomic<int> externChannels[3]{{13}, {14}, {15}};
std::atomic<int> ctrlMode{2}, deviceMode{3}, pcMode{3}, pcExtMode{3};
std::atomic<bool> localOn{true}, transposeOut{false}, useNrpn{true};
std::atomic<int> globalTranspose{0}, fineTune{0};
std::atomic<bool> dimLeds{false};
int totalTranspose() const {
    return globalTranspose.load() + (extRead(62) ? (extRead(63, 4) ^ 8) - 8 : 0);
}
void saveMidi(XmlElement &xml) const {
    xml.setAttribute("globalCh", globalChannel.load());
    xml.setAttribute("auxCh", auxChannel.load());
    xml.setAttribute("sectionCh", sectionChannels.load());
    for (int i = 0; i < 7; ++i)
        xml.setAttribute("layerCh" + String(i), layerChannels[i].load());
    for (int i = 0; i < 3; ++i)
        xml.setAttribute("externCh" + String(i), externChannels[i].load());
    xml.setAttribute("ctrlMode", ctrlMode.load());
    xml.setAttribute("deviceMode", deviceMode.load());
    xml.setAttribute("pcMode", pcMode.load());
    xml.setAttribute("pcExtMode", pcExtMode.load());
    xml.setAttribute("nrpn", useNrpn.load());
    xml.setAttribute("transposeOut", transposeOut.load());
}
void restoreMidi(const XmlElement &xml) {
    auto get = [&](String key, int def, int maxValue = 16) {
        return jlimit(0, maxValue, xml.getIntAttribute(key, def));
    };
    globalChannel = get("globalCh", 17, 17);
    auxChannel = get("auxCh", 16);
    sectionChannels = get("sectionCh", 0, 7);
    for (int i = 0; i < 7; ++i)
        layerChannels[i] = get("layerCh" + String(i), 0);
    for (int i = 0; i < 3; ++i)
        externChannels[i] = get("externCh" + String(i), 13 + i);
    ctrlMode = get("ctrlMode", 2, 3);
    deviceMode = get("deviceMode", 3, 3);
    pcMode = get("pcMode", 3, 3);
    pcExtMode = get("pcExtMode", 3, 3);
    useNrpn = xml.getBoolAttribute("nrpn", true);
    transposeOut = xml.getBoolAttribute("transposeOut");
    localOn = true;
}
static constexpr int groupLayers[3][3] = {{3,4,-1},{0,1,-1},{2,5,6}};
static constexpr int sectionCC[2][3] = {{9,33,42},{2,3,5}};
static constexpr int maskCC[2][3] = {{80,72,61},{81,88,75}};
static constexpr int focusCC[2][3] = {{82,109,115},{83,112,119}};
static constexpr int levelCC[7] = {34,63,43,13,14,37,39};
static int midiSection(int layer) { return layer < 2 ? 1 : layer == 3 || layer == 4 ? 0 : 2; }
static int sectionBits(int sec, int mask) {
    int bits = 0;
    for (int j = 0; j < 3 && groupLayers[sec][j] >= 0; ++j)
        if (mask & (1 << groupLayers[sec][j]))
            bits |= 1 << j;
    return bits;
}
static int layerBitsFor(int sec, int bits) {
    int mask = 0;
    for (int j = 0; j < 3 && groupLayers[sec][j] >= 0; ++j)
        if (bits & (1 << j))
            mask |= 1 << groupLayers[sec][j];
    return mask;
}
struct Routes {
    uint8 ch[7]{}, global{}, aux{}, mask{}, curve{};
    int8_t semitones{}, cents{};
    bool out{};
    bool dedicated(int c) const {
        return (aux == c && mask) || std::find(ch, ch + 7, c) != ch + 7;
    }
    bool receives(int c) const { return global == c || (global == 17 && !dedicated(c)); }
    void configure(Artist *a) const {
        em_tuning(a, semitones, cents);
        em_midi_route(a, mask, curve, global, aux, ch, out);
    }
};
Routes midiRoutes() const {
    Routes r;
    r.global = (uint8)globalChannel.load();
    r.aux = (uint8)auxChannel.load();
    r.mask = applied.auxEnabled ? applied.auxMask : 0;
    r.curve = applied.auxCurve;
    r.out = transposeOut;
    r.semitones = (int8_t)globalTranspose.load();
    r.cents = (int8_t)fineTune.load();
    const int sections = sectionChannels;
    for (int i = 0; i < 7; ++i) {
        int sec = midiSection(i);
        r.ch[i] = (uint8)layerChannels[(sections & (1 << sec)) ? groupLayers[sec][0] : i].load();
    }
    return r;
}
static int encodeFocus(MidiFocus f) {
    return f.organ | f.piano << 1 | f.synth << 2 | f.fx << 4 | int(f.sectionEdit) << 7 |
           int(f.fxPianoGroup) << 8 | int(f.fxSynthGroup) << 9;
}
static MidiFocus decodeFocus(int v) {
    return {v & 1, (v >> 1) & 1, (v >> 2) & 3, (v >> 4) & 7,
            bool(v & 128), bool(v & 256), bool(v & 512)};
}
std::atomic<int> midiFocus{0}, remoteFocus{-1};
std::atomic<int> rememberedMask[2][3]{};
std::atomic<int> focusIndex[2][3]{};
bool initSource = false;
void initMidiPanel(const ProgramPanel &x) {
    for (int s = 0; s < 2; ++s)
        for (int sec = 0; sec < 3; ++sec) {
            int mask = sectionBits(sec, x.masks[s]);
            rememberedMask[s][sec] = layerBitsFor(sec, mask);
            focusIndex[s][sec] = mask ? std::countr_zero((unsigned)mask) : 0;
        }
    const auto &f = focusIndex[x.scene];
    const int mask = x.masks[x.scene];
    int fx = mask ? std::countr_zero((unsigned)mask) : 0;
    midiFocus = encodeFocus({f[0], f[1], f[2], fx});
    remoteFocus = midiFocus.load();
    controlsDirty = false;
    for (auto &group : pendingControls)
        for (auto &value : group)
            value = 0;
    for (auto &packet : packets)
        packet = {};
}
struct Packet {
    int group = -1, number = -1, high = -1;
    int bankMsb = -1, bankLsb = -1;
    void clearNrpn() { group = number = high = -1; }
} packets[16];
struct MidiEdit {
    int gen, focus, group, number, value;
};
// One producer (audio), one consumer (program loader). No XML, directory
// traversal, locks or DSP reconstruction in a MIDI event callback.
static constexpr unsigned midiCapacity = 1024;
std::array<MidiEdit, midiCapacity> midiQueue{};
std::atomic<unsigned> midiRead{0}, midiWrite{0}, midiOverflow{0};
bool hasMidiJobs() const { return midiRead.load() != midiWrite.load(); }
void postMidi(int group, int number, int v, int focus = -1) {
    unsigned w = midiWrite.load();
    if (w - midiRead.load() >= midiCapacity) {
        ++midiOverflow;
        return;
    }
    midiQueue[w % midiCapacity] = {generation.load(), focus < 0 ? midiFocus.load() : focus, group, number, v};
    midiWrite = w + 1;
    ready.notify_one();
}
void receiveControls(int ch, int k, int v) {
    auto &s = packets[ch];
    if (k == 99) {
        s.clearNrpn();
        if (useNrpn)
            s.group = v;
    } else if (k == 98 || k == 6 || k == 38 || k == 121) {
        if (k == 98 && s.group >= 0 && s.number < 0)
            s.number = v;
        else if (k == 6 && s.number >= 0 && s.high < 0)
            s.high = v;
        else {
            if (k == 38 && s.high == 0 && useNrpn && (s.group == 2 || s.group == 3) &&
                isMidiEdit(s.group, s.number))
                postMidi(s.group, s.number, v);
            s.clearNrpn();
        }
    } else if (isMidiEdit(0, k))
        postMidi(0, k, v);
}
void midiProgramChange(int pos, int step = 0) {
    if (step && pos < 0 && liveSlot >= 0)
        pos = bankCapacity + liveSlot.load();
    if (pos >= bankCapacity) {
        selectLive((pos - bankCapacity + step % 8 + 8) % 8);
        return;
    }
    std::vector<BankEntry> entries;
    bool protect;
    String revisionId;
    if (!readBanks(entries, protect, revisionId))
        return;
    if (step) {
        if (pos < 0)
            pos = bankHint.load();
        if (pos < 0) {
            const auto path = artistPath();
            for (int i = 0; i < bankCapacity; ++i)
                if (entries[i].patch.path == path) { pos = i; break; }
        }
        if (pos < 0 && step < 0)
            pos = 0;
        const int direction = step > 0 ? 1 : -1;
        while (step) {
            int tries = 0;
            do {
                pos = (pos + direction + bankCapacity) % bankCapacity;
                if (++tries > bankCapacity)
                    return;
            } while (entries[pos].patch.name.isEmpty());
            step -= direction;
        }
    }
    if (!isPositiveAndBelow(pos, bankCapacity))
        return;
    const auto &s = entries[pos].patch;
    if (s.name.isEmpty())
        return;
    if (s.data.isEmpty())
        openArtist(File(s.path), nullptr, {}, {}, -1, false, -1, pos);
    else
        recallProgram(s, -1, pos);
}
// Called only by work() with the program mutex held.
void drainMidi(std::unique_lock<std::mutex> &lock) {
    unsigned r = midiRead.load(), end = midiWrite.load();
    int pc = -1, step = 0;
    bool changed = false;
    while (r != end) {
        auto &m = midiQueue[r++ % midiCapacity];
        if (m.group == -1) {
            pc = m.number;
            step = 0;
            continue;
        }
        if (m.group == -3) {
            step += m.number;
            continue;
        }
        if (m.gen != generation || programRequest.isNotEmpty() || pc >= 0 || step)
            continue;
        if (m.group == -4) {
            auto &part = partRequests[m.number % 3];
            part.slot = m.value;
            part.scene = m.number / 3;
            changed = true;
        } else if (m.group == -2) {
            int i = m.number;
            if (panel.kinds[i] || (desired.io.force & (1 << i)))
                continue;
            desired.io.force |= 1 << i;
            if (midiSection(i) == 2 && desired.paths[i].isEmpty()) {
                int base = (363 + 51 * (i == 2 ? 0 : i - 4)) * 8;
                if (!MidiMap::read(desired, base + 80))
                    desired.set(base, 1, 1);
            }
            changed = true;
        } else
            changed |= applyMidiEdit(desired, decodeFocus(m.focus), m.group, m.number, m.value);
    }
    if (changed) {
        ++programTicket;
        queuedEdit = true;
    }
    if (pc >= 0 || step) {
        lock.unlock();
        midiProgramChange(pc, step);
        lock.lock();
    }
    midiRead = end;
}
void receiveProgram(int ch, int pc) {
    auto &s = packets[ch];
    const int msb = s.bankMsb < 0 ? int(liveSlot >= 0) : s.bankMsb;
    const int lsb = s.bankLsb < 0 ? (msb ? 0 : jmax(0, bankHint.load()) / 128) : s.bankLsb;
    // A new unbanked PC refers to the current Program/Live bank (manual p. 56).
    s.bankMsb = s.bankLsb = -1;
    if (msb >= 2 && msb <= 4) {
        int sec = 4 - msb, slot = lsb * 128 + pc;
        if ((pcExtMode.load() & 2) && isPositiveAndBelow(slot, partCapacity(sec)))
            postMidi(-4, sec + 3 * scene.load(), slot);
        return;
    }
    if (!(pcMode.load() & 2))
        return;
    if (msb == 0 && lsb < 4)
        postMidi(-1, 128 * lsb + pc, 0);
    else if (msb == 1 && lsb == 0 && pc < 8)
        postMidi(-1, bankCapacity + pc, 0);
}
void focusFromMidi(int sec, int index, bool changeFx) {
    MidiFocus f = decodeFocus(midiFocus.load());
    (sec == 0 ? f.organ : sec == 1 ? f.piano : f.synth) = index;
    if (changeFx || midiSection(f.fx) == sec)
        f.fx = groupLayers[sec][index];
    midiFocus = encodeFocus(f);
    remoteFocus = encodeFocus(f);
}
// A previously silent layer needs the same preparation as a panel press.
// The audio thread can change its mask now, but the loader allocates its voice.
int prepareMidiLayers(int mask) {
    for (int i = 0; i < 7; ++i) {
        int bit = 1 << i;
        if (!(mask & bit) || panel.kinds[i])
            continue;
        if (i < 2 && !initSource && applied.paths[i].isEmpty()) {
            mask &= ~bit;
            continue;
        }
        if (!level(i))
            level(i) = 70;
        postMidi(-2, i, 0);
    }
    return mask;
}
void receivePanel(int k, int v) {
    auto f = decodeFocus(midiFocus.load());
    if (k == 31) {
        int sec = jmin(2, v);
        focusFromMidi(sec, sec == 0 ? f.organ : sec == 1 ? f.piano : f.synth, true);
    }
    if (k == 118) {
        f.sectionEdit = v >= 64;
        midiFocus = encodeFocus(f);
        remoteFocus = encodeFocus(f);
    }
    for (int s = 0; s < 2; ++s)
        for (int sec = 0; sec < 3; ++sec) {
            int group = layerBitsFor(sec, 7);
            auto &mem = rememberedMask[s][sec];
            if (k == sectionCC[s][sec]) {
                if (int current = layers[s].load() & group)
                    mem = current;
                if (v >= 64)
                    layers[s].fetch_or(prepareMidiLayers(mem ? mem.load() : 1 << groupLayers[sec][0]));
                else
                    layers[s].fetch_and(~group);
            }
            if (k == maskCC[s][sec]) {
                mem = prepareMidiLayers(layerBitsFor(sec, v));
                layers[s] = (layers[s].load() & ~group) | mem;
            }
            if (k == focusCC[s][sec]) {
                int index = jmin(sec == 2 ? 2 : 1, v);
                focusIndex[s][sec] = index;
                if (s == scene)
                    focusFromMidi(sec, index, false);
            }
        }
    if (k == 8) {
        scene = int(v >= 64);
        for (int sec = 0; sec < 3; ++sec)
            focusFromMidi(sec, focusIndex[scene.load()][sec], false);
    }
    if (k == 7)
        static_cast<AudioProcessorParameter *>(knobs[0])->setValue(v / 127.f);
    for (int i = 0; i < 7; ++i)
        if (k == levelCC[i])
            level(i) = (100 * v + 63) / 127;
    if (k >= 16 && k <= 24 && (!f.organ || f.sectionEdit))
        bars[k - 16] = (8 * v + 63) / 127;
    if (k == 108) {
        if (rotary.load())
            rotary = v < 64 ? 1 : 2;
        else
            bypassFast = v >= 64;
    }
    if (k == 110)
        drive = v;
}
