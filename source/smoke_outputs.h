{
    OutputSettings settings;
    OutputStage stage;
    stage.reset(48000);
    AudioBuffer<float> audio(4, 120);
    auto feed = [&](float value) {
        for (int c = 0; c < 4; ++c)
            FloatVectorOperations::fill(audio.getWritePointer(c), c % 2 ? -value : value, 120);
        stage.process(audio, 4, settings);
    };
    auto check = [&](int i, float expected) {
        for (int c = 0; c < 4; ++c)
            if (!(std::abs(audio.getSample(c, i) - (c % 2 ? -expected : expected)) < .0001f))
                return false;
        return true;
    };
    feed(1.f);
    if (!check(0, .95f))
        return 861;
    settings.limiter = false;
    feed(1.f);
    if (!check(119, .975f))
        return 862;
    feed(1.f);
    if (!check(119, 1.f))
        return 863;
    settings.gainDb = 20;
    for (int k = 1; k <= 6; ++k) {
        feed(.2f);
        if (!check(119, .2f * std::pow(10.f, k / 6.f)))
            return 864;
    }
    settings.limiter = true;
    feed(.2f);
    feed(.2f);
    if (!check(119, .9f + 1.1f / 12.f))
        return 865;
    XmlElement xml("Ember");
    xml.setAttribute("outputGainDb", -99);
    settings.restore(xml);
    stage.reset(48000);
    feed(1.f);
    if (settings.gainDb != -24 || !settings.limiter || !check(0, .063095734f))
        return 866;
    xml.setAttribute("outputGainDb", 99);
    settings.restore(xml);
    if (settings.gainDb != 24)
        return 867;
    settings.limiter = false;
    settings.restore(XmlElement("Ember"));
    if (settings.gainDb != 0 || !settings.limiter)
        return 868;
    std::cout << "PASS: output gain, limiter knee, bypass, quad ramps and legacy defaults" << std::endl;
}
// Main + auxiliary stereo, routing persistence, a held old Program and the
// one-bus standalone device configuration. Detached UI, no hardware I/O.
{
    MemoryBlock original;
    p.getStateInformation(original);
    auto stereo = p.getBusesLayout(), quad = stereo;
    if (p.getBusCount(false) != 2 || p.getTotalNumOutputChannels() != 2)
        return 250;
    quad.outputBuses.getReference(1) = AudioChannelSet::stereo();
    if (!p.setBusesLayout(quad))
        return 251;
    p.prepareToPlay(48000, 1024);
    auto run = [&](int note, bool reset = true) {
        int n = p.getTotalNumOutputChannels();
        AudioBuffer<float> b(n, 1024);
        MidiBuffer m;
        std::array<float, 4> peaks{};
        const ScopedLock lock(p.getCallbackLock());
        if (reset)
            p.reset();
        if (note >= 0)
            m.addEvent(MidiMessage::noteOn(1, note, (uint8)110), 73);
        for (int j = 0; j < 5; ++j) {
            for (int c = 0; c < n; c++)
                FloatVectorOperations::fill(b.getWritePointer(c), .8f, 1024);
            p.processBlock(b, m);
            m.clear();
            if (reset && !j && b.getMagnitude(0, 73) > .000001f)
                throw 252;
            for (int c = 0; c < n; ++c)
                peaks[c] = jmax(peaks[c], b.getMagnitude(c, 0, 1024));
        }
        return peaks;
    };
    auto mask = [](const auto &peaks) {
        int result = 0;
        for (int j = 0; j < 4; j++)
            if (peaks[j] > 1.e-6f)
                result |= 1 << j;
        return result;
    };
    auto &o = p.output;
    for (int i = 0; i < 7; ++i) {
        o.global[1] = i;
        auto peaks = run(60);
        constexpr int masks[] = {3, 12, 1, 2, 4, 8, 15};
        if (mask(peaks) != masks[i] || (i == 6 && (peaks[0] != peaks[2] || peaks[1] != peaks[3])))
            return 253;
    }
    // Three sound sources connected to one cabinet. Auto must follow the
    // first active send, not just the first configured send.
    EditState e;
    int rev, gen;
    if (!p.readEdit(e, rev, gen)) return 269;
    e.io.force |= 12;
    for (int base : {222*8,660*8}) {
        e.set(base+135,1,1);
        e.set(base+406,3,7);
    }
    if (!p.sendEdit(e,gen) || !waitEdit()) return 270;
    p.rotary=1;
    o.global[0]=2;
    o.global[1]=3;
    o.global[3]=4;
    for (int layers : {13,5,4}) {
        p.layers[0]=layers;
        auto peaks=run(60);
        if (mask(peaks)!=(layers==13 ? 1 : layers==5 ? 2 : 4)) {
            std::cerr<<"Auto "<<layers<<" produced "<<mask(peaks)<<std::endl;
            return 271;
        }
    }
    o.global[6]=7;
    if (mask(run(60))!=1)return 272;
    o.global[6]=5;
    if (mask(run(60))!=8)return 273;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())return 274;
    o.global[1]=6;
    ui.shifted = true;
    ui.hardwareAction(150);
    ui.shifted = false;
    auto turn = [&](int delta) {
        ui.recorded = false;
        ui.hardwareAction(141, delta);
        ui.commitPatch();
        return waitEdit();
    };
    if (ui.programDial != Face::ProgramDial::outputs || !turn(1) || !o.perProgram)
        return 254;
    ui.hardwareAction(143);
    ui.hardwareAction(147);
    if (!turn(3) || o.buses[1] != 4)
        return 255;
    ui.hardwareAction(143);
    ui.hardwareAction(143);
    if (!turn(1) || ui.edit.outputs[1] != 1 || mask(run(60)) != 4)
        return 256;
    auto r = o.resolve(ui.edit.outputs);
    if (r[2] != 4 || r[6] != 8)
        return 257;
    ui.hardwareAction(143);
    if (!turn(3))
        return 258;
    ui.hardwareAction(143);
    ui.hardwareAction(148);
    if (o.resolve(ui.edit.outputs)[5] != 5)
        return 259;
    selectView(1);
    int oldScroll = p.scroll;
    p.scroll = 3600;
    snapshot("Output-preview");
    p.scroll = oldScroll;
    selectView(0);
    ui.hardwareAction(158);
    auto saved = p.captureProgram();
    MemoryBlock host;
    p.getStateInformation(host);
    o.gainDb = 6;
    o.limiter = false;
    // Current sound is on output 3. A new Init uses the main pair; do
    // not move the old key to 1-2 between load completion and release.
    if (!p.openArtist(init).wasOk() || !waitEdit() || mask(run(-1, false)) != 4 || mask(run(65, false)) != 7)
        return 260;
    p.reset();
    if (!p.recallProgram(saved).wasOk() || !waitEdit() || mask(run(60)) != 4)
        return 261;
    if (o.gainDb != 6 || o.limiter)
        return 869;
    o.perProgram = false;
    if (mask(run(60)) != 15)
        return 262;
    o.buses[1] = 0;
    p.setStateInformation(host.getData(), (int)host.getSize());
    if (!waitEdit() || !o.perProgram || o.buses[1] != 4 || mask(run(60)) != 4)
        return 263;
    if (!p.setBusesLayout(stereo))
        return 264;
    p.prepareToPlay(48000, 256);
    if (mask(run(60)) != 1)
        return 265;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit() || o.perProgram || o.global[1] != 0 || mask(run(60)) != 3)
        return 266;
    p.reset();
    {
        Piano device(true);
        auto layout = device.getBusesLayout();
        if (device.getTotalNumOutputChannels() != 2 || device.getTotalNumInputChannels() != 0 ||
            device.getBus(false, 0)->getDefaultLayout().size() != 4)
            return 267;
        layout.outputBuses.getReference(0) = AudioChannelSet::canonicalChannelSet(4);
        if (!device.checkBusesLayoutSupported(layout) || !device.setBusesLayout(layout) ||
            device.getTotalNumOutputChannels() != 4)
            return 268;
    }
    std::cout << "PASS: stereo / quad, all seven output maps, OLED, Follow, saved routing and held tails"
              << std::endl;
}
