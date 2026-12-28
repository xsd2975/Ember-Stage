// Inside processBlock. The host stream and the virtual keyboard are kept
// separate so Global Out cannot echo incoming DAW notes back to the track.
auto incoming = [&](const MidiMessageMetadata &meta, bool local) {
    if (meta.numBytes < 1)
        return;
    const uint8 raw = meta.data[0];
    const int status = raw & 240, ch = raw & 15;
    const int offset = jlimit(0, n - 1, meta.samplePosition);
    if (raw >= 0xf0) {
        if (raw == 0xf8 || raw == 0xfa || raw == 0xfb || raw == 0xfc || (raw == 0xf2 && meta.numBytes == 3)) {
            emit(offset);
            uint8 a = raw == 0xf2 ? meta.data[1] & 127 : 0, b = raw == 0xf2 ? meta.data[2] & 127 : 0;
            em_program_event(artist, raw, a, b);
            tailEvent(raw, a, b);
        }
        return;
    }
    if (meta.numBytes < (status == 192 || status == 208 ? 2 : 3))
        return;
    const uint8 key = meta.data[1] & 127;
    uint8 value = meta.numBytes >= 3 ? meta.data[2] & 127 : 0;
    const bool global = routes.receives(ch + 1), dedicated = routes.dedicated(ch + 1);
    const bool device = deviceMode.load() & 2;
    if (status == 192) {
        if (global && ((pcMode.load() | pcExtMode.load()) & 2))
            receiveProgram(ch, key);
        return;
    }
    if (!local && status == 176 && key < 120) {
        int pedalIndex = PedalSettings::index(key);
        // Let a pedal pressed before learning release its original owner.
        bool held = pedalIndex >= 2 && pedals.held[ch][pedalIndex - 2].down;
        if (!held && mappedCC(ch, key, value, [&](const Destination &d, MidiFocus f, int v) {
                emit(offset);
                playTarget(d, f, v);
                if (d.live >= 0 && d.live < 6)
                    p[d.live] = knobs[d.live]->get();
                if (d.live >= 30 && d.live <= 32) {
                    if (d.live == 31) control(208, (uint8)v, 0);
                    else control(176, d.live == 30 ? 1 : 11, (uint8)v);
                }
                syncProgram();
            })) return;
    }
    if (status == 176 && (key == 0 || key == 32)) {
        if (global && ((pcMode.load() | pcExtMode.load()) & 2))
            (key == 0 ? packets[ch].bankMsb : packets[ch].bankLsb) = value;
        return;
    }
    if (status == 128 || status == 144) {
        if (!local && !global && !dedicated && status == 144 && value)
            return;
        if (status == 144 && value)
            value = (uint8)velocityInput(value);
        const int vel = status == 144 ? value : 0;
        emit(offset);
        if (local) {
            outgoingNote(at, key, vel);
            if (!localOn && vel)
                return;
        }
        if (local || global || !vel)
            externEvent(outgoing, at, raw, key, value, local);
        if (tailEvent(raw, key, value, local))
            (local ? em_local_event : em_program_event)(artist, raw, key, value);
        if (vel) {
            playing[key] |= uint16(1u << ch);
            velocity = vel;
        } else
            playing[key] &= uint16(~(1u << ch));
        lights[key] = playing[key] != 0;
        return;
    }
    if (status == 208) {
        if (global && device) {
            emit(offset);
            morph[1] = key;
            control(raw, key, 0);
            externEvent(outgoing, at, raw, key, 0, false);
        }
        return;
    }
    if (status == 224) {
        if ((global && device) || dedicated || (key == 0 && value == 64)) {
            emit(offset);
            tailEvent(raw, key, value);
            em_program_event(artist, raw, key, value);
            if (global && device)
                externEvent(outgoing, at, raw, key, value, false);
        }
        return;
    }
    if (status != 176)
        return;
    const bool allOff = key == 120 || key == 123;
    const int pedalId = PedalSettings::index(key);
    const bool isPedal = key == 64 || key == 66 || key == 67;
    const bool isDevice = pedalId >= 0 || key == 1;
    const bool heldPedal = pedalId >= 2 && pedals.held[ch][pedalId - 2].down;
    const bool allowed = global && (isDevice ? device : (ctrlMode.load() & 2) != 0);
    if (!allOff && !allowed && !heldPedal && !(isPedal && (dedicated || !value)))
        return;
    emit(offset);
    if (pedalId >= 0 && (allowed || heldPedal)) {
        pedalInput(pedalId, ch, value, at, [&](uint8 cc, uint8 v) {
            tailEvent(raw, cc, v);
            em_program_event(artist, raw, cc, v);
            if (cc == 64)
                pedal = sustainChannels != 0;
            if (cc == 11)
                morph[2] = v;
            if (cc == 4 && values[8] == 2)
                morph[0] = v;
            if (cc == 8 || cc == 108)
                receivePanel(cc,v);
            externEvent(outgoing, at, raw, cc, v, false);
        });
        syncProgram();
        return;
    }
    tailEvent(raw, key, value);
    em_program_event(artist, raw, key, value);
    if (allOff) {
        for (auto &c : morph)
            c = 0;
        pedals.reset();
        clearLights();
        stopOutputs(at);
    } else if (allowed) {
        if (key == 84)
            tapEvent(at, value >= 64);
        if (key == 1)
            morph[0] = value;
        if (!isDevice) {
            receivePanel(key, value);
            receiveControls(ch, key, value);
            if (key == 7)
                p[0] = knobs[0]->get();
        }
    }
    if (key == 64)
        pedal = sustainChannels != 0;
    if (allowed && !allOff)
        externEvent(outgoing, at, raw, key, value, false);
    syncProgram();
};
auto local = localEvents.begin();
for (auto meta : midi) {
    while (local != localEvents.end() && (*local).samplePosition <= meta.samplePosition) {
        incoming(*local, true);
        ++local;
    }
    incoming(meta, false);
}
for (; local != localEvents.end(); ++local)
    incoming(*local, true);
snapshotMidiPanel();
