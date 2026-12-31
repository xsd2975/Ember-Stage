// Inside smoke.cpp main. Compare both channels across a real async swap.
// Run the same tests with White Grand and with the self-contained Init.
{
    MemoryBlock original;
    p.getStateInformation(original);
    auto restore = [&](const MemoryBlock &state) {
        p.setStateInformation(state.getData(), (int)state.getSize());
        return waitEdit();
    };
    auto take = [&](int mode, bool change, std::vector<float> &out) {
        if (!restore(original))
            return false;
        if (mode == 3) {
            EditState e;
            int rev, gen;
            if (!p.readEdit(e, rev, gen))
                return false;
            constexpr int base = 222 * 8;
            e.set(base + 232, 1, 1);
            e.set(base + 234, 7, 80);
            e.set(base + 293, 7, 86);
            e.set(base + 328, 7, 72);
            if (!p.sendEdit(e, gen) || !waitEdit())
                return false;
        }
        AudioBuffer<float> b(2, 256);
        MidiBuffer m;
        for (int j = 0; j < 255; ++j) {
            if (j == 0)
                m.addEvent(MidiMessage::noteOn(1, 60, (uint8)96), 13);
            if (j == 5 && (mode == 1 || mode == 2))
                m.addEvent(MidiMessage::controllerEvent(1, mode == 1 ? 64 : 66, 127), 33);
            if (j == (mode ? 12 : 54))
                m.addEvent(MidiMessage::noteOff(1, 60), 19);
            if (j == 24 && change && (p.openArtist(p.tineProgram()).failed() || !waitEdit()))
                return false;
            if (j == 54 && (mode == 1 || mode == 2))
                m.addEvent(MidiMessage::controllerEvent(1, mode == 1 ? 64 : 66, 0), 37);
            {
                const ScopedLock audio(p.getCallbackLock());
                p.processBlock(b, m);
            }
            if (j >= 24)
                for (int c = 0; c < 2; ++c)
                    out.insert(out.end(), b.getReadPointer(c), b.getReadPointer(c) + 256);
        }
        return true;
    };
    for (int mode = 0; mode < 4; ++mode) {
        std::vector<float> ref, test;
        if (!take(mode, false, ref) || !take(mode, true, test) || ref.size() != test.size())
            return 134;
        float peak = 0, error = 0;
        for (size_t i = 0; i < ref.size(); ++i) {
            if (!std::isfinite(ref[i]) || !std::isfinite(test[i]))
                return 135;
            peak = jmax(peak, std::abs(test[i]));
            error = jmax(error, std::abs(ref[i] - test[i]));
        }
        std::cout << "Transition " << mode << " peak " << peak << " max error " << error << std::endl;
        if (error > 1.e-6f || peak < 1.e-5f)
            return 136;
    }
    if (!restore(original))
        return 137;
    AudioBuffer<float> b(2, 256);
    MidiBuffer midi;
    auto send = [&](MidiMessage event) {
        midi.addEvent(event, 0);
        const ScopedLock audio(p.getCallbackLock());
        p.processBlock(b, midi);
    };
    for (int ch = 1; ch <= 3; ++ch) {
        send(MidiMessage::noteOn(ch, 60, (uint8)101));
        if (p.openArtist(p.tineProgram()).failed() || !waitEdit())
            return 138;
        if (ch == 2) {
            send(MidiMessage::noteOff(1, 60));
            if (!p.lights[60])
                return 139;
        }
    }
    send(MidiMessage::allSoundOff(1));
    if (p.lights[60] || b.getMagnitude(0, 256) > 1.e-6f || !restore(original))
        return 140;
    std::cout << "PASS: key, sustain, sostenuto, delay, repeated swaps and panic" << std::endl;

    const int initial = p.level(0);
    ui.selectLive(0);
    p.level(0) = 38;
    ui.selectLive(7);
    p.level(0) = 63;
    MemoryBlock state;
    p.getStateInformation(state);
    auto xml = AudioProcessor::getXmlFromBinary(state.getData(), (int)state.getSize());
    auto *live = xml ? xml->getChildByName("Live") : nullptr;
    if (!live || live->getIntAttribute("active") != 7 || live->getNumChildElements() != 2)
        return 141;
    ui.selectLive(-1);
    if (!waitEdit() || p.level(0) != initial || !restore(state) || p.liveSlot != 7 || p.level(0) != 63)
        return 142;
    p.scroll = 1234;
    p.sound[0] = 3;
    ui.selectLive(0);
    if (!waitEdit() || p.level(0) != 38 || p.scroll != 1234 || p.sound[0] != 3)
        return 143;
    ui.selectLive(-1);
    if (!waitEdit() || p.level(0) != initial)
        return 144;
    ui.selectLive(7);
    if (!waitEdit() || p.level(0) != 63)
        return 145;
    MemoryBlock reloaded;
    p.getStateInformation(reloaded);
    if (reloaded.getSize() > state.getSize() + 32 || !restore(original) || p.liveSlot != -1 ||
        p.liveName(0).isNotEmpty())
        return 146;
    std::cout << "PASS: Live autosave, host state, global controls and return Program" << std::endl;

    auto button = [&](int id) {
        auto pos = Point<float>(ui.centres[id][0], ui.centres[id][1]).transformedBy(ui.projection());
        click(pos.x, pos.y);
    };
    button(137);
    button(137);
    if (!ui.memoryProtect || ui.bankMode != Face::BankMode::store || bankFile.getFile().existsAsFile())
        return 147;
    button(144);
    button(149);
    button(137);
    if (!waitEdit() || p.liveSlot != 3 || bankFile.getFile().existsAsFile())
        return 148;
    ui.selectLive(-1);
    if (!waitEdit())
        return 149;
    ui.setMemoryProtect(false);
    p.level(0) = 47;
    button(137);
    ui.storeName = "Smoke Test";
    ui.bankCursor = 509;
    button(137);
    if (!waitEdit() || ui.bankSlot != 509 || ui.bankName(509) != "Smoke Test")
        return 150;
    const auto storedKey = ui.presetKey();
    if (!storedKey.startsWith("bank:") || !ui.starPreset(storedKey))
        return 923;
    button(158);
    button(148);
    button(146);
    ui.bankCursor = 510;
    button(146);
    if (ui.bankSlot != 510 || ui.bankName(509).isNotEmpty())
        return 151;
    button(147);
    ui.bankCursor = 511;
    button(146);
    if (ui.bankSlot != 511 || ui.bankName(510).isNotEmpty())
        return 152;
    button(158);
    p.level(0) = 79;
    if (!ui.refreshBanks())
        return 153;
    ui.loadProgramAt(7, 63);
    if (!waitEdit() || ui.bankSlot != 511 || p.level(0) != 47 || p.currentPreset() != "Smoke Test")
        return 154;
    if (ui.presetKey() != storedKey || !ui.catalog.stars.contains(storedKey))
        return 924;
    ui.libraryView.open(Face::Library::favorites);
    if (ui.libraryView.count(1) != 1 || ui.libraryView.items.front().code != "H:88")
        return 925;
    ui.libraryView.close();
    if (!ui.starPreset(storedKey))
        return 926;
    // The destination is audible, but the current Program and host state
    // must remain untouched. Browse through an empty slot before returning.
    p.level(0) = 0;
    MemoryBlock before, during;
    p.getStateInformation(before);
    button(137);
    button(152);
    button(153);
    auto waitPreview = [&]() {
        for (int i = 0; i < 3000 && p.previewState == Piano::Preview::loading; ++i)
            Thread::sleep(10);
        return p.previewState == Piano::Preview::ready;
    };
    if (!waitPreview() || ui.bankCursor != 511)
        return 159;
    p.getStateInformation(during);
    if (before != during || p.level(0) != 0)
        return 160;
    auto auditionPeak = [&]() {
        const ScopedLock audio(p.getCallbackLock());
        p.reset();
        float peak = 0;
        midi.addEvent(MidiMessage::noteOn(1, 60, (uint8)100), 0);
        for (int i = 0; i < 16; ++i) {
            p.processBlock(b, midi);
            midi.clear(); // consume Global Out, never loop it back into the next block
            peak = jmax(peak, b.getMagnitude(0, 256));
        }
        return peak;
    };
    const float preview = auditionPeak();
    button(158);
    const float cancelled = auditionPeak();
    std::cout << "Store preview peak " << preview << ", after cancel " << cancelled << std::endl;
    if (preview < 1.e-5f || cancelled > 1.e-6f || p.previewState != Piano::Preview::off)
        return 161;
    button(137);
    button(144);
    button(149);
    if (!waitPreview() || auditionPeak() < 1.e-5f || p.liveSlot != -1)
        return 162;
    button(158);
    if (auditionPeak() > 1.e-6f)
        return 163;
    std::cout << "PASS: bank and Live audition kept original host state" << std::endl;
    // An unrenamed Init copy has the same path and title as fresh Init.
    if (!restore(original))
        return 156;
    button(137);
    ui.bankCursor = 507;
    button(137);
    MemoryBlock stored;
    p.getStateInformation(stored);
    if (!restore(original) || ui.bankSlot != -1 || !restore(stored) || ui.bankSlot != 507)
        return 157;
    ui.selectLive(1);
    ui.selectLive(-1);
    if (!waitEdit() || ui.bankSlot != 507)
        return 158;
    auto version = ui.bankVersion;
    ui.setMemoryProtect(true);
    ui.bankVersion = version;
    ui.setMemoryProtect(false);
    if (!ui.memoryProtect || ui.bankVersion == version || !restore(original))
        return 155;
    ui.exitProgramUI();
    std::cout << "PASS: protected banks, Store to Live, Swap, Move, reload and stale writes" << std::endl;
}
