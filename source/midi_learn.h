// Inside Piano. Persistent target IDs use physical panel IDs for fixed controls,
// 240+ for the dock and 260+ for parameters behind the three display encoders.
// A route always names a parameter, never an action such as Store or Init.
struct Destination {
    int id;
    const char *name;
    int group = -1, number = -1; // CC, NRPN or internal field
    int live = -1;               // 0..5 dock, 10..16 gain, 20..26 layer, 30..32 Morph
    const MidiMap::Field *field() const { return MidiMap::find(group, number); }
    int scopes() const {
        if (auto *a = field()) {
            switch (a->area) {
            case MidiMap::effects:
                return 6;
            case MidiMap::perf:
            case MidiMap::voice:
                return 3;
            case MidiMap::program:
                return 0;
            default:
                return 2;
            }
        }
        return 0;
    }
    int layer(MidiFocus f) const {
        if (!scopes())
            return 0;
        switch (field()->area) {
        case MidiMap::effects:
            return MidiMap::bus(f) + 1;
        case MidiMap::perf:
        case MidiMap::voice:
            return f.synth + 1;
        case MidiMap::piano:
            return f.piano + 1;
        default:
            return f.organ + 1;
        }
    }
    MidiFocus focus(MidiFocus f, int layerIndex) const {
        if (!layerIndex || !scopes())
            return f;
        int k = layerIndex - 1;
        switch (field()->area) {
        case MidiMap::effects: {
            constexpr int buses[] = {3, 0, 1, 2, 5, 6};
            f.fx = buses[k];
            break;
        }
        case MidiMap::perf:
        case MidiMap::voice:
            f.synth = k;
            break;
        case MidiMap::piano:
            f.piano = k;
            break;
        default:
            f.organ = k;
            break;
        }
        return f;
    }
};
static constexpr Destination destinations[] = {{97, "Master level", 0, 7, 0},
                                               {98, "Rotary drive", 0, 110, 40},
                                               {99, "Rotary on", -1, -1, 41},
                                               {100, "Rotor stop", 4, 100},
                                               {101, "Rotary speed", 0, 108, 42},
                                               {102, "Organ on", -1, -1, 50},
                                               {117, "Piano on", -1, -1, 51},
                                               {159, "Synth on", -1, -1, 52},
                                               {118, "Piano A level", 0, 34, 10},
                                               {120, "Piano B level", 0, 63, 11},
                                               {160, "Synth A level", 0, 43, 12},
                                               {103, "Organ A level", 0, 13, 13},
                                               {105, "Organ B level", 0, 14, 14},
                                               {162, "Synth B level", 0, 37, 15},
                                               {164, "Synth C level", 0, 39, 16},
                                               {119, "Piano A on", -1, -1, 20},
                                               {121, "Piano B on", -1, -1, 21},
                                               {161, "Synth A on", -1, -1, 22},
                                               {104, "Organ A on", -1, -1, 23},
                                               {106, "Organ B on", -1, -1, 24},
                                               {163, "Synth B on", -1, -1, 25},
                                               {165, "Synth C on", -1, -1, 26},
                                               {88, "Drawbar 1", 0, 16},
                                               {89, "Drawbar 2", 0, 17},
                                               {90, "Drawbar 3", 0, 18},
                                               {91, "Drawbar 4", 0, 19},
                                               {92, "Drawbar 5", 0, 20},
                                               {93, "Drawbar 6", 0, 21},
                                               {94, "Drawbar 7", 0, 22},
                                               {95, "Drawbar 8", 0, 23},
                                               {96, "Drawbar 9", 0, 24},
                                               {108, "Organ octave", 0, 12},
                                               {110, "Organ model", 2, 16},
                                               {111, "Vib / Chorus", 2, 19},
                                               {112, "Vib / Chorus on", 2, 20},
                                               {113, "Perc volume", 2, 23},
                                               {114, "Perc decay", 2, 22},
                                               {115, "Perc harmonic", 2, 21},
                                               {116, "Percussion", 2, 18},
                                               {122, "Acoustics", 2, 44},
                                               {123, "Piano unison", 2, 40},
                                               {124, "KB Touch", 2, 43},
                                               {125, "Dyn Comp", 2, 42},
                                               {128, "Piano timbre", 2, 41},
                                               {129, "Piano octave", 0, 35},
                                               {131, "Wheel Morph", 0, 1, 30},
                                               {132, "Aftertouch Morph", -1, -1, 31},
                                               {133, "Pedal Morph", 0, 11, 32},
                                               {145, "Layer scene", 0, 8, 43},
                                               {166, "KB Hold", 4, 101},
                                               {167, "Arp run", 0, 77},
                                               {168, "Synth octave", 0, 44},
                                               {179, "LFO amount", 0, 54},
                                               {180, "LFO rate", 0, 79},
                                               {181, "Osc control", 0, 56},
                                               {182, "Osc env amount", 4, 102},
                                               {183, "Filter frequency", 0, 59},
                                               {184, "Filter resonance", 0, 60},
                                               {185, "Filter env amount", 0, 73},
                                               {186, "LFO target", 3, 81},
                                               {187, "Filter on", 4, 103},
                                               {188, "Synth unison", 3, 18},
                                               {191, "Arp rate", 0, 74},
                                               {192, "Glide", 0, 48},
                                               {193, "Arp mode", 3, 72},
                                               {194, "Arp range / Gate env", 0, 76},
                                               {197, "Voice mode", 3, 16},
                                               {198, "Vibrato", 3, 19},
                                               {199, "Layer effects", 4, 104},
                                               {204, "Mod 1 rate", 0, 86},
                                               {205, "Mod 1 amount", 0, 85},
                                               {206, "Mod 2 rate", 0, 90},
                                               {207, "Mod 2 amount", 0, 89},
                                               {208, "Amp drive", 0, 101},
                                               {209, "Mid frequency", 0, 107},
                                               {210, "Bass", 0, 102},
                                               {211, "Mid", 0, 103},
                                               {212, "Treble", 0, 104},
                                               {213, "Delay tempo", 0, 94},
                                               {214, "Delay feedback", 0, 95},
                                               {215, "Delay mix", 0, 93},
                                               {216, "Comp amount", 0, 117},
                                               {217, "Reverb mix", 0, 113},
                                               {218, "Mod 1 on", 2, 64},
                                               {219, "Mod 2 on", 2, 72},
                                               {220, "Amp / EQ on", 2, 80},
                                               {221, "Mod 1 type", 2, 65},
                                               {222, "Mod 2 type", 2, 73},
                                               {223, "Amp type", 2, 81},
                                               {224, "Reverb type", 2, 105},
                                               {225, "Delay effects", 4, 105},
                                               {226, "Delay filter", 2, 92},
                                               {228, "Delay on", 2, 88},
                                               {229, "Comp on", 2, 96},
                                               {230, "Reverb on", 2, 104},
                                               {231, "Reverb tone", 2, 106},
                                               {241, "Touch", -1, -1, 1},
                                               {242, "Release", -1, -1, 2},
                                               {243, "Timbre", -1, -1, 3},
                                               {244, "Space", -1, -1, 4},
                                               {245, "Key up", -1, -1, 5},
                                               {260, "Osc attack", 0, 52},
                                               {261, "Osc decay", 0, 53},
                                               {262, "Osc release", 0, 57},
                                               {263, "Filter attack", 0, 49},
                                               {264, "Filter decay", 0, 50},
                                               {265, "Filter release", 0, 51},
                                               {266, "Amp attack", 0, 68},
                                               {267, "Amp decay", 0, 69},
                                               {268, "Amp release", 0, 71},
                                               {269, "Filter type", 3, 51},
                                               {270, "Filter tracking", 3, 50},
                                               {271, "Filter drive", 3, 49},
                                               {272, "LFO wave", 3, 80},
                                               {273, "Osc semitones", 0, 55},
                                               {274, "Osc fine", 0, 47},
                                               {275, "Vibrato rate", 0, 46},
                                               {276, "Vibrato amount", 0, 45},
                                               {277, "Vibrato delay", 3, 20},
                                               {278, "Arp direction", 3, 74},
                                               {279, "Arp zigzag", 3, 75},
                                               {280, "Extern CC 1", 4, 106},
                                               {281, "Extern CC 2", 4, 107},
                                               {282, "Extern program", 4, 108},
                                               {283, "Filter velocity", 3, 64},
                                               {284, "Amp velocity", 3, 56},
                                               {285, "Osc velocity", 3, 32},
                                               {286, "Env to pitch", 3, 33},
                                               {287, "Sample bright", 3, 8},
                                               {288, "Oscillator", 3, 2},
                                               {289, "Sample dynamics", 4, 109},
                                               {290, "Note priority", 3, 17}};
static const Destination *destination(int id) {
    for (auto &d : destinations)
        if (d.id == id)
            return &d;
    return nullptr;
}
// The audio callback reads exactly one coherent configuration per CC. All
// per-gesture state belongs to the audio thread, including pickup crossing.
struct Binding {
    int id = 0, layer = 0, low = 0, high = 127, curve = 1, mode = 0;
    bool reverse = false, pickup = false;
    uint32 pack() const {
        return uint32(id | layer << 9 | low << 12 | high << 19 | curve << 26 | mode << 28 |
                      int(reverse) << 30) |
               (uint32(pickup) << 31);
    }
    static Binding unpack(uint32 v) {
        return {int(v & 511),     int(v >> 9 & 7),  int(v >> 12 & 127),   int(v >> 19 & 127),
                int(v >> 26 & 3), int(v >> 28 & 3), bool(v & (1u << 30)), bool(v >> 31)};
    }
    int scale(int raw) const {
        float t = raw / 127.f;
        if (curve == 0)
            t = std::sqrt(t);
        if (curve == 2)
            t *= t;
        if (reverse)
            t = 1.f - t;
        return low + roundToInt((high - low) * t);
    }
};
static constexpr int routeCount = 16 * 120;
static_assert(std::atomic<uint64>::is_always_lock_free);
struct LearnState {
    uint64 stamp = 0;
    int gen = -1, focus = -1, last = -1, sent = -1, observed = -1;
    bool caught = false;
};
struct ControllerBank {
    std::atomic<uint64> entries[routeCount]{};
    LearnState runtime[routeCount]{};
    // -1 idle, -2 armed, otherwise a captured channel/CC (muted until resolved).
    std::atomic<int> listen{-1};
    std::atomic<uint32> revision{0};
    Binding get(int slot) const { return Binding::unpack(uint32(entries[slot].load())); }
    void set(int slot, Binding b) {
        uint64 seq = ++revision;
        entries[slot] = b.id ? (seq << 32) | b.pack() : 0;
    }
};
std::unique_ptr<ControllerBank> mappings = std::make_unique<ControllerBank>();

// Exact MIDI range for discrete selectors. Signed fields are scaled across
// their whole usable range, not encoded as raw two's complement CC data.
static int fieldCode(MidiMap::Field a, const EditState &e, int value) {
    if (a.limit >= 0)
        return a.group ? (value * a.limit + 63) / 127 : value;
    if (a.width == 7)
        return value;
    int span = a.width == 4 && !MidiMap::read(e, 40) ? 1 : -a.limit;
    return 64 - span + (value * 2 * span + 63) / 127;
}
int targetValue(const Destination &d, MidiFocus f, const EditState &e) const {
    int k = d.live;
    if (k >= 0 && k < 6)
        return roundToInt(knobs[k]->get() * 127.f);
    if (k >= 10 && k <= 16)
        return (levels[k - 10] * 127 + 50) / 100;
    if (k >= 20 && k <= 26)
        return (layers[scene.load()] & (1 << (k - 20))) ? 127 : 0;
    if (k >= 30 && k <= 32)
        return morph[k - 30];
    if (k == 40)
        return drive;
    if (k == 41)
        return rotary ? 127 : 0;
    if (k == 42)
        return (rotary ? rotary == 2 : bypassFast.load()) ? 127 : 0;
    if (k == 43)
        return scene ? 127 : 0;
    if (k >= 50)
        return (layers[scene.load()] & layerBitsFor(k - 50, 7)) ? 127 : 0;
    const auto a = MidiMap::resolve(*d.field(), e, f);
    if (a.area == MidiMap::drawbarB && !f.organ)
        return (bars[d.id - 88] * 127 + 4) / 8;
    int value = MidiMap::encode(a, e);
    if (a.limit < 0 && a.width < 7) {
        int span = a.width == 4 && !MidiMap::read(e, 40) ? 1 : -a.limit;
        return jlimit(0, 127, ((value - 64 + span) * 127 + span) / (2 * span));
    }
    return a.group && a.limit > 0 ? (value * 127 + a.limit / 2) / a.limit : value;
}
void playTarget(const Destination &d, MidiFocus f, int v) {
    int k = d.live;
    if (k >= 0 && k < 6)
        static_cast<AudioProcessorParameter *>(knobs[k])->setValue(v / 127.f);
    else if (k >= 10 && k <= 16)
        levels[k - 10] = (100 * v + 63) / 127;
    else if (k >= 20 && k <= 26) {
        int bit = 1 << (k - 20);
        auto &mask = layers[scene.load()];
        if (v >= 64)
            mask.fetch_or(prepareMidiLayers(bit));
        else
            mask.fetch_and(~bit);
    } else if (k >= 30 && k <= 32)
        morph[k - 30] = v;
    else if (k == 40)
        drive = v;
    else if (k == 41) {
        if (rotary.load())
            bypassFast = rotary.load() == 2;
        rotary = v < 64 ? 0 : bypassFast.load() ? 2 : 1;
    } else if (k == 42 || k == 43)
        receivePanel(d.number, v);
    else if (k >= 50)
        receivePanel(sectionCC[scene.load()][k - 50], v);
    else {
        auto a = MidiMap::resolve(*d.field(), applied, f);
        if (a.area == MidiMap::drawbarB && (!f.organ || f.sectionEdit)) {
            bars[d.id - 88] = (8 * v + 63) / 127;
            if (!f.sectionEdit)
                return;
        }
        postMidi(d.group, d.number, fieldCode(a, applied, v), encodeFocus(f));
    }
}

// Return true even when waiting for pickup, so the original CC cannot leak.
template <class Apply> bool mappedCC(int ch, int cc, int raw, Apply apply) {
    if (cc >= 120)
        return false;
    int index = 120 * ch + cc;
    int state = mappings->listen.load();
    if (state == -2 && mappings->listen.compare_exchange_strong(state, index)) {
        packets[ch].clearNrpn();
        return true;
    }
    if (state == index)
        return true;
    uint64 stamp = mappings->entries[index].load();
    if (!stamp)
        return false;
    if (cc == 99 || cc == 98 || cc == 6 || cc == 38)
        packets[ch].clearNrpn();
    auto b = Binding::unpack(uint32(stamp));
    const auto &d = *destination(b.id);
    auto f = d.focus(decodeFocus(midiFocus), b.layer);
    auto &s = mappings->runtime[index];
    int current = targetValue(d, f, applied);
    int scope = d.layer(f);
    if (s.stamp != stamp || s.gen != generation || s.focus != scope) {
        s = {stamp, generation.load(), scope};
    }
    int v = b.scale(raw);
    if (b.mode) {
        // Relative encoders: two's complement or binary offset.
        int delta = b.mode == 1 ? (raw < 64 ? raw : raw - 128) : raw - 64;
        if (!delta)
            return true;
        if (b.curve == 0)
            delta *= 2;
        if (b.curve == 2 && std::abs(delta) > 1)
            delta /= 2;
        // Keep fractional steps and multiple changes queued in one block.
        int from = s.sent < 0 || (current != s.observed && std::abs(current - s.sent) > 1) ? current : s.sent;
        v = jlimit(b.low, b.high, from + (b.reverse ? -delta : delta));
    } else if (b.pickup) {
        if (s.caught && current != s.observed && std::abs(current - s.sent) > 1)
            s.caught = false;
        int at = jlimit(b.low, b.high, current);
        if (std::abs(v - at) <= 1 || (s.last >= 0 && (s.last - at) * (v - at) <= 0))
            s.caught = true;
        s.last = v;
        if (!s.caught)
            return true;
    }
    s.sent = v;
    s.observed = current;
    apply(d, f, v);
    return true;
}

struct VelocityMap {
    struct Node {
        int x, y, bend = 0; // Curvature of the segment to the right.
        bool operator==(const Node &) const = default;
    };
    static constexpr int maxNodes = 16;
    std::vector<Node> nodes{{1, 1}, {127, 127}};
    int floor = 1, ceiling = 127, fixed = 0;
    static constexpr int anchors[] = {1, 32, 64, 96, 127};
    bool operator==(const VelocityMap &) const = default;
    int segment(float v) const {
        int i = 0;
        while (i + 2 < (int)nodes.size() && v > nodes[i + 1].x)
            ++i;
        return i;
    }
    // A monotone rational curve. At the midpoint, bend moves the handle
    // up or down by at most 45% of the segment's height.
    float value(float v) const {
        const int i = segment(v);
        const auto &a = nodes[i], &b = nodes[i + 1];
        const float t = (v - a.x) / (b.x - a.x), k = a.bend * .009f;
        return a.y + (b.y - a.y) * (t * (1 + k) / (1 + k * (2 * t - 1)));
    }
    int map(int v) const {
        if (!v || fixed)
            return v ? fixed : 0;
        return jlimit(floor, ceiling, (int)std::floor(value((float)v) + .5f));
    }
};
// Editors and project saves share the nodes. MIDI reads only one precomputed
// byte per note, without locking, allocating or evaluating the curve.
struct VelocityState {
    mutable CriticalSection lock;
    VelocityMap curve;
    std::atomic<uint8> table[128]{};
    VelocityState() {
        for (int i = 0; i < 128; ++i)
            table[i] = (uint8)i;
    }
    VelocityMap load() const {
        const ScopedLock guard(lock);
        return curve;
    }
    void store(const VelocityMap &next) {
        const ScopedLock guard(lock);
        curve = next;
        for (int i = 1; i < 128; ++i)
            table[i].store((uint8)curve.map(i), std::memory_order_relaxed);
    }
} velocityMap;
std::atomic<int> lastStrike{0};
std::atomic<unsigned> strikes[128]{};
int velocityInput(int raw) {
    int v = velocityMap.table[raw].load(std::memory_order_relaxed);
    ++strikes[raw];
    lastStrike = (raw << 8) | v;
    return v;
}

void saveControllers(XmlElement &xml) const {
    xml.setAttribute("version", 2);
    auto a = velocityMap.load();
    xml.setAttribute("min", a.floor);
    xml.setAttribute("max", a.ceiling);
    xml.setAttribute("fixed", a.fixed);
    xml.setAttribute("nodes", (int)a.nodes.size());
    for (int i = 0; i < (int)a.nodes.size(); ++i) {
        xml.setAttribute("x" + String(i), a.nodes[i].x);
        xml.setAttribute("v" + String(i), a.nodes[i].y);
        xml.setAttribute("bend" + String(i), a.nodes[i].bend);
    }
    for (int i = 0; i < routeCount; ++i) {
        auto b = mappings->get(i);
        if (!b.id)
            continue;
        auto &x = *xml.createNewChildElement("Map");
        x.setAttribute("channel", i / 120 + 1);
        x.setAttribute("cc", i % 120);
        x.setAttribute("target", b.id);
        x.setAttribute("name", destination(b.id)->name);
        x.setAttribute("layer", b.layer);
        x.setAttribute("low", b.low);
        x.setAttribute("high", b.high);
        x.setAttribute("curve", b.curve);
        x.setAttribute("mode", b.mode);
        x.setAttribute("reverse", b.reverse);
        x.setAttribute("pickup", b.pickup);
    }
}
// Validate the whole profile before replacing anything. Old host states
// have no profile, and therefore get the original identity mapping.
bool restoreControllers(const XmlElement *xml) {
    std::array<Binding, routeCount> next{};
    VelocityMap a;
    if (xml) {
        const int version = xml->getIntAttribute("version");
        if (!xml->hasTagName("EmberControllers") || (version != 1 && version != 2))
            return false;
        a.floor = xml->getIntAttribute("min");
        a.ceiling = xml->getIntAttribute("max");
        a.fixed = xml->getIntAttribute("fixed", -1);
        if (a.floor < 1 || a.ceiling < a.floor || a.ceiling > 127 || !isPositiveAndBelow(a.fixed, 128))
            return false;
        const int count = version == 1 ? 5 : xml->getIntAttribute("nodes");
        if (count < 2 || count > VelocityMap::maxNodes)
            return false;
        a.nodes.clear();
        for (int i = 0; i < count; ++i) {
            const int x = version == 1 ? VelocityMap::anchors[i] : xml->getIntAttribute("x" + String(i));
            const int y = xml->getIntAttribute("v" + String(i));
            const int bend = version == 1 ? 0 : xml->getIntAttribute("bend" + String(i), 101);
            if ((i == 0 ? x != 1 : x <= a.nodes.back().x) || x > 127 ||
                y < (i ? a.nodes.back().y : 1) || y > 127 || bend < -100 || bend > 100 ||
                (i == count - 1 && (x != 127 || bend != 0)))
                return false;
            a.nodes.push_back({x, y, bend});
        }
        for (auto *x : xml->getChildIterator()) {
            int ch = x->getIntAttribute("channel"), cc = x->getIntAttribute("cc", -1);
            if (!x->hasTagName("Map") || ch < 1 || ch > 16 || !isPositiveAndBelow(cc, 120))
                return false;
            auto &b = next[120 * (ch - 1) + cc];
            if (b.id)
                return false;
            b.id = x->getIntAttribute("target");
            auto *d = destination(b.id);
            b.layer = x->getIntAttribute("layer");
            b.low = x->getIntAttribute("low");
            b.high = x->getIntAttribute("high", 127);
            b.curve = x->getIntAttribute("curve", 1);
            b.mode = x->getIntAttribute("mode");
            b.pickup = x->getBoolAttribute("pickup");
            b.reverse = x->getBoolAttribute("reverse");
            if (!d || b.layer < 0 || b.layer > d->scopes() || b.low < 0 || b.high > 127 || b.low > b.high ||
                !isPositiveAndBelow(b.curve, 3) || !isPositiveAndBelow(b.mode, 3))
                return false;
        }
    }
    mappings->listen = -1;
    velocityMap.store(a);
    for (int i = 0; i < routeCount; ++i)
        if (next[i].id || mappings->entries[i].load())
            mappings->set(i, next[i]);
    ++mappings->revision;
    return true;
}
