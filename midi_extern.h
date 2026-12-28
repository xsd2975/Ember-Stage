// Inside Piano. Manual pp. 46-47 and 63. Audio-thread state only.
// Each source key keeps the actual transmitted pitch even if the octave,
// transpose or split changes before release. Index 16 is the local keyboard.
struct ExternRoute {
    int channel = 0;
    uint8 keys[17][128]{}; // pitch + 1, zero means no outstanding note
    uint8 velocity[17][128]{};
    uint16 inputCount[128]{}, generated[128]{};
    int generator = 0; // direct (including Gate), Arp, Poly
    int values[3]{};       // CC7, user CC 1, user CC 2
    int program = 0;
    bool pedal = false, bent = false;
    bool pedalRemote = false, bendRemote = false;
};
ExternRoute extRoutes[3];
uint16 extOwners[16][128]{};
int extGeneration = -1, extRevision = -1;
bool extEcho = false;
int extGlobal = -1;
uint16 extLoopback = 0;

static int extUI(int i) { return i == 0 ? 2 : i + 4; }
static int extBase(int i) { return (363 + 51 * i) * 8; }
int extRead(int bit, int width = 1) const {
    int n = 0;
    for (int b = bit; b < bit + width; ++b)
        n = n * 2 + (((applied.io.base[b / 8] ^ applied.io.delta[b / 8]) >> (7 - b % 8)) & 1);
    return n;
}
static void extCC(MidiBuffer &out, int at, int ch, int cc, int v) {
    out.addEvent(MidiMessage::controllerEvent(ch, cc, v), at);
}
void extRelease(MidiBuffer &out, int at, ExternRoute &r, uint8 &held, uint8 release = 0) {
    if (held) {
        const int pitch = held - 1;
        held = 0;
        if (!--extOwners[r.channel - 1][pitch])
            out.addEvent(MidiMessage::noteOff(r.channel, pitch, release), at);
    }
}
void extAttack(MidiBuffer &out, int at, ExternRoute &r, int key, uint8 velocity) {
    if (!extOwners[r.channel - 1][key]++)
        out.addEvent(MidiMessage::noteOn(r.channel, key, velocity), at);
}
// After each foreground render, before advancing the block position.
// Generated steps never pass through the keyboard input or MIDI echo path.
void externArp(MidiBuffer &out, int at) {
    const uint32 *steps = nullptr;
    const auto count = em_extern_notes(artist, &steps);
    for (size_t j = 0; j < count; ++j) {
        const auto step = steps[j];
        auto &r = extRoutes[(step >> 16) & 3];
        if (!r.channel || !r.generator)
            continue;
        int key = int((step >> 8) & 127), pos = at + int(step >> 18);
        auto velocity = uint8(step & 127);
        if (velocity) {
            ++r.generated[key];
            extAttack(out, pos, r, key, velocity);
        } else if (r.generated[key]) {
            --r.generated[key];
            uint8 note = uint8(key + 1);
            extRelease(out, pos, r, note);
        }
    }
}
void extKeyDown(MidiBuffer &out, int at, ExternRoute &r, int pitch, uint8 velocity) {
    if (r.generator) {
        if (!r.inputCount[pitch]++)
            em_extern_key(artist, uint8(&r - extRoutes), uint8(pitch), velocity);
    } else
        extAttack(out, at, r, pitch, velocity);
}
void extKeyUp(MidiBuffer &out, int at, ExternRoute &r, uint8 &note, uint8 release) {
    if (!r.generator)
        return extRelease(out, at, r, note, release);
    if (note) {
        if (!--r.inputCount[note - 1])
            em_extern_key(artist, uint8(&r - extRoutes), uint8(note - 1), 0);
        note = 0;
    }
}
// Rebuild only from keys still physically held. Do not transfer latched
// echoes, generated steps or notes sent on an abandoned MIDI channel.
void extRevoice(MidiBuffer &out, int at, ExternRoute &r, int generator, int clearSources) {
    if (r.generator) {
        em_extern_clear(artist, uint8(&r - extRoutes));
        for (int k = 0; k < 128; ++k) {
            r.inputCount[k] = 0;
            while (r.generated[k]) {
                --r.generated[k];
                uint8 note = uint8(k + 1);
                extRelease(out, at, r, note);
            }
        }
    } else {
        for (int s = 0; s < (generator ? 17 : clearSources); ++s)
            for (auto note : r.keys[s])
                extRelease(out, at, r, note);
    }
    for (int s = 0; s < clearSources; ++s)
        std::fill_n(r.keys[s], 128, uint8{});
    const bool rebuild = r.generator || generator;
    r.generator = generator;
    if (rebuild)
        for (int s = clearSources; s < 17; ++s)
            for (int key = 0; key < 128; ++key)
                if (auto note = r.keys[s][key])
                    extKeyDown(out, at, r, note - 1, r.velocity[s][key]);
}
void extReleaseKeys(MidiBuffer &out, int at, ExternRoute &r, bool localToo) {
    extRevoice(out, at, r, r.generator, localToo ? 17 : 16);
}
void extResetDevices(MidiBuffer &out, int at, ExternRoute &r, bool resetPedal, bool resetBend) {
    if (resetPedal && r.pedal) {
        extCC(out, at, r.channel, 64, 0);
        r.pedal = false;
    }
    if (resetBend && r.bent) {
        out.addEvent(MidiMessage::pitchWheel(r.channel, 8192), at);
        r.bent = false;
    }
}
void externPanic(MidiBuffer &out, int at) {
    // Do not send channel-wide CC120/123 to other instruments sharing the port.
    for (auto &r : extRoutes)
        if (r.channel) {
            extReleaseKeys(out, at, r, true);
            extResetDevices(out, at, r, true, true);
        }
}

int extDestination(int i) const {
    const int ui = extUI(i);
    const int mask = 1 << ui;
    if (!(layers[scene.load()].load() & mask) ||
        (applied.auxEnabled && (applied.auxMask & mask)) || !extRead(extBase(i) + 80))
        return 0;
    return jlimit(0, 16, externChannels[i].load());
}
int extValue(int i, int control) {
    const int base = control ? extBase(i) + (control == 1 ? 300 : 331) : 2666 + 31 * i;
    int n = extRead(base, 7);
    if (control == 0) {
        const int percent = level(extUI(i)).load();
        if ((100 * n + 63) / 127 != percent)
            n = (percent * 127 + 50) / 100;
    }
    int scaled = 127 * n;
    for (int j = 0; j < 3; ++j)
        scaled += morph[j].load() * (extRead(base + 7 + 8 * j, 8) - 127);
    return jlimit(0, 127, (scaled + 63) / 127);
}
// Program changes are sent only on actual dial changes or an opted-in
// Program load. Moving a bank selector or changing MIDI channels is silent.
void extSync(MidiBuffer &out, int at, bool local = true, int from = 0) {
    const bool loading = extGeneration != generation.load();
    const bool changed = extRevision != revision.load();
    const bool echo = applied.ext.echo;
    const bool receiveDevices = (deviceMode.load() & 2) != 0;
    const int global = globalChannel.load();
    int destinations[3]{};
    uint16 loopback = 0;
    for (int i = 0; i < 3; ++i) {
        destinations[i] = extDestination(i);
        if (destinations[i])
            loopback |= uint16(1u << (destinations[i] - 1));
    }
    // In Omni, a cable returning one Extern output can feed the other
    // Extern destinations, then come back again. Exclude the entire set.
    const bool resetEcho = extEcho && (!echo || extGlobal != global || (loopback & ~extLoopback));
    extLoopback = loopback;
    extGeneration = generation.load();
    extRevision = revision.load();
    extEcho = echo;
    extGlobal = global;
    // Release all obsolete routes before sending new program selections.
    for (int i = 0; i < 3; ++i) {
        auto &r = extRoutes[i];
        if (!r.channel)
            continue;
        if (loading || r.channel != destinations[i]) {
            extReleaseKeys(out, at, r, true);
            extResetDevices(out, at, r, true, true);
            r.channel = 0;
        } else if (changed || resetEcho || !receiveDevices) {
            if (resetEcho)
                extReleaseKeys(out, at, r, false);
            const bool resetRemote = resetEcho || !receiveDevices;
            extResetDevices(out, at, r, (resetRemote && r.pedalRemote) || !extRead(extBase(i) + 63),
                            (resetRemote && r.bendRemote) || !extRead(extBase(i) + 58));
        }
    }
    for (int i = 0; i < 3; ++i) {
        const int ch = destinations[i];
        if (!ch)
            continue;
        auto &r = extRoutes[i];
        const bool initial = !r.channel;
        r.channel = ch;
        const int mode = extRead(extBase(i) + 128, 2);
        const int generator = extRead(extBase(i) + 127) && mode < 2 ? 1 + mode : 0;
        if (r.generator != generator)
            extRevoice(out, at, r, generator, 0);
        const auto &cfg = applied.ext.layers[i];
        const bool sendLoad = loading && cfg.sendOnLoad;
        const bool maySend = local || (echo && from >= 1 && from <= 16 && !(loopback & (1 << (from - 1))));
        const int pc = extRead(extBase(i) + 111, 7);
        if (sendLoad || (maySend && !initial && pc != r.program)) {
            if (cfg.msb >= 0)
                extCC(out, at, ch, 0, cfg.msb);
            if (cfg.lsb >= 0)
                extCC(out, at, ch, 32, cfg.lsb);
            out.addEvent(MidiMessage::programChange(ch, pc), at);
        }
        r.program = pc;
        for (int j = 0; j < 3; ++j) {
            const int value = extValue(i, j);
            if (sendLoad || (maySend && !initial && value != r.values[j]))
                extCC(out, at, ch, j == 0 ? 7 : cfg.cc[j - 1], value);
            r.values[j] = value;
        }
    }
}
void externBegin(MidiBuffer &out) { extSync(out, 0); }

// Match the active split boundaries computed by Rust. MIDI has no per-key
// gain field, so use the fixed boundary rather than a velocity crossfade.
bool extZone(int ui, int key) const {
    int first = 0;
    for (int j = 0; j < 3; ++j)
        if (panel.split[j]) {
            if (key < panel.split[j])
                return (applied.io.zones[ui] & (((1 << (j + 1)) - 1) & ~((1 << first) - 1))) != 0;
            first = j + 1;
        }
    return first == 0 || (applied.io.zones[ui] & (15 << first)) != 0;
}
void externEvent(MidiBuffer &out, int at, uint8 status, uint8 k, uint8 v, bool local) {
    const int type = status & 0xf0;
    const int source = local ? 16 : status & 15;
    if (type == 176 && (k == 120 || k == 123))
        return externPanic(out, at);
    if (type == 176 || type == 208)
        extSync(out, at, local, source + 1);
    if (!local && (!extEcho || (extLoopback & (1 << source))))
        return;
    for (int i = 0; i < 3; ++i) {
        auto &r = extRoutes[i];
        const int ch = r.channel;
        if (!ch)
            continue;
        const int base = extBase(i);
        const auto &cfg = applied.ext.layers[i];
        if (type == 128 || type == 144) {
            auto &held = r.keys[source][k];
            extKeyUp(out, at, r, held, type == 128 ? v : 0);
            if (type != 144 || !v || !extZone(extUI(i), k))
                continue;
            const int octave = (extRead(base + 54, 4) ^ 8) - 8;
            // Echo can pass through a DAW which already transposed the input.
            const int transpose = local || !transposeOut ? totalTranspose() : 0;
            const int pitch = k + 12 * octave + transpose;
            if (!isPositiveAndBelow(pitch, 128))
                continue;
            // Provisional velocity curves with fixed end points.
            const int amount = (int(v) * (127 - v) + 95) / 190;
            const auto velocity = (uint8)jlimit(1, 127, int(v) + (1 - cfg.velocity) * amount);
            held = (uint8)(pitch + 1);
            r.velocity[source][k] = velocity;
            extKeyDown(out, at, r, pitch, velocity);
        } else if (type == 224 && extRead(base + 58)) {
            const int bend = k + (v << 7);
            out.addEvent(MidiMessage::pitchWheel(ch, bend), at);
            r.bent = bend != 8192;
            r.bendRemote = !local;
        } else if (type == 208 && (cfg.devices & ExternSettings::pressure)) {
            out.addEvent(MidiMessage::channelPressureChange(ch, k), at);
        } else if (type == 176) {
            if (k == 64 && extRead(base + 63)) {
                extCC(out, at, ch, 64, v);
                r.pedal = v != 0;
                r.pedalRemote = !local;
            }
            if ((k == 1 && (cfg.devices & ExternSettings::wheel)) ||
                (k == 11 && (cfg.devices & ExternSettings::control)))
                extCC(out, at, ch, k, v);
            if (k == 4 || (k == 11 && sound[7] == 1)) {
                if (cfg.devices & ExternSettings::swell)
                    extCC(out, at, ch, 4, v);
                if (sound[8] == 1 && (cfg.devices & ExternSettings::volume))
                    extCC(out, at, ch, 7, v);
            }
            if (k == 7 && sound[8] == 1 && (cfg.devices & ExternSettings::volume))
                extCC(out, at, ch, 7, v);
        }
    }
}
