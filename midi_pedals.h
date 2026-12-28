// Piano, manual pp. 60-61. MIDI is already digitised. The jack model is
// kept for recall; continuous data is not subjected to a second taper.
struct PedalSettings {
    enum Field {
        ctrlType,
        ctrlGain,
        swellType,
        swellGain,
        sustainType,
        sustainRight,
        tp1Left,
        tp1Mid,
        tp2Left,
        tp2Mid,
        tp2Right,
        rotorType,
        rotorFunc,
        footType,
        footA,
        footB,
        count
    };
    enum Action {
        native,
        panelAssigned,
        sceneHold,
        sceneToggle,
        pump,
        clockTap,
        vibrato,
        programUp,
        programDown,
        rotorHold,
        rotorToggle,
        controlPedal
    };
    static constexpr int maximum[] = {5, 9, 4, 9, 4, 2, 10, 10, 11, 11, 2, 2, 1, 3, 10, 10};
    static constexpr const char *keys[] = {
        "ctrlType", "ctrlGain", "swellType", "swellGain", "sustainType", "sustainRight", "tp1Left", "tp1Mid",
        "tp2Left",  "tp2Mid",   "tp2Right",  "rotorType", "rotorFunc",   "footType",     "footA",   "footB"};
    static int minimum(int i) { return i == footA || i == footB ? 1 : 0; }
    std::atomic<int> v[count]{};
    // Pack raw CC and the value after gain/polarity into one coherent UI reading.
    std::atomic<int> meter[9]{};
    std::atomic<unsigned> changes{0};
    PedalSettings() {
        v[sustainType] = 1; // Keep CC64 half damping for existing projects.
        v[footA] = v[footB] = 1;
        for (auto &m : meter)
            m = -1;
    }
    void save(XmlElement &xml) const {
        for (int i = 0; i < count; ++i)
            xml.setAttribute(String("pedal_") + keys[i], v[i].load());
    }
    void restore(const XmlElement &xml) {
        for (int i = 0; i < count; ++i)
            v[i] = jlimit(minimum(i), maximum[i],
                          xml.getIntAttribute(String("pedal_") + keys[i], i == sustainType ? 1 : minimum(i)));
    }
    // Capture the assignment and polarity on press. Releasing after a page
    // edit or a Program change must still release the original destination.
    struct Press {
        int action{}, value{};
        bool inverted{}, down{}, panelScene{}, panelTap{};
    };
    Press held[16][7]{};
    int owners[controlPedal + 1]{};
    bool gate(int action, bool down) {
        auto &n = owners[action];
        if (down)
            return ++n == 1;
        return n > 0 && --n == 0;
    }
    void reset() {
        std::fill(std::begin(owners), std::end(owners), 0);
        for (auto &channel : held)
            for (auto &press : channel)
                press = {};
        for (auto &m : meter)
            m = -1;
        ++changes;
    }
    static int index(int cc) {
        switch (cc) {
        case 11:
            return 0;
        case 4:
            return 1;
        case 64:
            return 2;
        case 67:
            return 3;
        case 66:
            return 4;
        case 70:
            return 5;
        case 65:
            return 6;
        case 26:
            return 7;
        case 27:
            return 8;
        default:
            return -1;
        }
    }
    void show(int id, int raw, int adjusted) {
        const int value = (raw << 8) | adjusted;
        if (meter[id].exchange(value) != value)
            ++changes;
    }
    uint8 gain(int i, int value) const { return (uint8)jmin(127, (value * (10 + v[i].load()) + 5) / 10); }
} pedals;

template <class Send> void pedalInput(int id, int ch, int rawValue, int at, Send send) {
    using S = PedalSettings;
    auto &cfg = pedals.v;
    if (id < 2) {
        auto v = pedals.gain(id ? S::swellGain : S::ctrlGain, rawValue);
        pedals.show(id, rawValue, v);
        send(id ? 4 : 11, v);
        return;
    }
    auto &press = pedals.held[ch][id - 2];
    const int type = cfg[S::sustainType], foot = cfg[S::footType];
    if (!press.down) {
        if (id == 8 && foot < 2)
            return;
        press.inverted =
            (id == 2 && type == 4) || (id == 6 && cfg[S::rotorType] == 2) || (id >= 7 && (foot & 1));
        if (id == 2 || id == 5) {
            int right = cfg[id == 2 ? S::sustainRight : S::tp2Right];
            press.action = right == 0 ? S::native : right == 1 ? S::rotorHold : S::rotorToggle;
        } else if (id == 3 || id == 4)
            press.action = cfg[(type == 2 ? S::tp1Left : S::tp2Left) + id - 3];
        else if (id == 6)
            press.action = cfg[S::rotorFunc] ? S::rotorHold : S::rotorToggle;
        else
            press.action = cfg[id == 7 ? S::footA : S::footB];
        press.panelScene = applied.scenePedal;
        press.panelTap = tapEnabled;
    }
    int v = press.inverted ? 127 - rawValue : rawValue;
    if (id == 2 && type != 1 && type != 2)
        v = v >= 64 ? 127 : 0;
    pedals.show(id, rawValue, v);
    const bool down = v >= 64, edge = down != press.down;
    press.down = down;
    press.value = v;
    const int action = press.action;
    if (id == 2 || id == 5)
        send(64, jmax(v, pedals.held[ch][id == 2 ? 3 : 0].value));
    else if (action == S::native)
        send(id == 3 ? 67 : 66, v);
    else if (action == S::controlPedal)
        send(11, pedals.gain(S::ctrlGain, v));
    if (!edge)
        return;
    const int level = down ? 127 : 0;
    auto hold = [&](int kind, int cc) {
        if (pedals.gate(kind, down))
            send(cc, level);
    };
    switch (action) {
    case S::panelAssigned:
        if (press.panelScene && down)
            send(8, scene ? 0 : 127);
        if (press.panelTap && pedals.gate(S::clockTap, down))
            tapEvent(at, down);
        hold(S::vibrato, 15);
        hold(S::pump, 87);
        break;
    case S::sceneHold:
        hold(action, 8);
        break;
    case S::sceneToggle:
        if (down)
            send(8, scene ? 0 : 127);
        break;
    case S::pump:
        hold(action, 87);
        break;
    case S::clockTap:
        if (pedals.gate(action, down))
            tapEvent(at, down, true);
        break;
    case S::vibrato:
        hold(action, 15);
        break;
    case S::programUp:
    case S::programDown:
        if (down)
            postMidi(-3, action == S::programUp ? 1 : -1, 0);
        break;
    case S::rotorHold:
        hold(action, 108);
        break;
    case S::rotorToggle:
        if (down)
            send(108, (rotary ? rotary == 2 : bypassFast.load()) ? 0 : 127);
        break;
    }
}
