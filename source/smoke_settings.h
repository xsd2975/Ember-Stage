{
    MemoryBlock original, stored;
    p.getStateInformation(original);
    int before = ui.view;
    selectView(1);
    selectView(3);
    if (ui.view != Face::settingsView || p.view != Face::settingsView || !ui.settingsBackdrop.isValid())
        return 501;
    auto press = [&](Point<float> a) { click(a.x, a.y); };
    auto tab = [&](int i) { press(ui.settingsTabBox(i).getCentre()); };
    auto step = [&](int i, int direction = 1) {
        press(ui.settingsControl(i).getCentre().translated(100.f * direction, 0));
    };
    auto escape = [&] { return editor->keyPressed(KeyPress(KeyPress::escapeKey)); };
    for (int i = 0; i < (int)std::size(ui.tabNames); ++i) {
        tab(i);
        if (ui.settingsTab != i)
            return 502;
        snapshot("Settings-" + String(ui.tabNames[i]));
    }
    tab(Face::systemTab);
    step(4, -1);
    step(5);
    step(13);
    if (!ui.settingsReset || !escape() || ui.settingsReset || p.globalTranspose != -1 || p.fineTune != 1)
        return 503;
    editor->setSize(1045, 585);
    if (ui.defaultWindowWidth() != 1200)
        return 876;
    press(ui.settingsDefaultButton().getCentre());
    if (ui.flashTop != "Default window size saved" || OutputSettings::defaultsFile().existsAsFile())
        return 877;
    step(0);
    if (editor->getWidth() != 1080)
        return 504;
    {
        auto another = std::make_unique<Piano>();
        std::unique_ptr<AudioProcessorEditor> window(another->createEditor());
        if (window->getWidth() != 1045 || window->getHeight() != 585)
            return 878;
        static_cast<Face *>(window.get())->applyWindowSpace({0, 0, 950, 600});
        if (window->getWidth() != 950 || ui.defaultWindowWidth() != 1045)
            return 879;
        press(ui.settingsDefaultButton().getCentre());
        if (window->getWidth() != 950 || ui.defaultWindowWidth() != 1080)
            return 880;
    }
    if (!ui.windowSizeFile().deleteFile() || ui.defaultWindowWidth() != 1200)
        return 881;
    std::cout << "PASS: default window size, exact drag width, smaller display and independent open windows" << std::endl;
    step(0, -1);
    if (editor->getWidth() != 900)
        return 505;
    // 1920 x 1080 at 125%, excluding the taskbar and the window frame.
    ui.applyWindowSpace({0, 0, 1520, 776});
    for (int i = 0; i < 8; ++i)
        step(0);
    if (editor->getWidth() != 1385 || editor->getHeight() != 776 ||
        !ui.settingsPage().rows[0].value.contains("MAX"))
        return 521;
    snapshot("Settings-max");
    step(0, -1);
    if (editor->getWidth() != 1320)
        return 522;
    editor->setBoundsConstrained({0, 0, 2100, 1176});
    if (editor->getWidth() != 1385 || editor->getHeight() != 776)
        return 523;
    ui.applyWindowSpace({0, 0, 3000, 1600});
    step(0);
    step(0);
    step(0);
    if (editor->getWidth() != 2100 || editor->getHeight() != 1176)
        return 524;
    step(0);
    if (editor->getWidth() != 2400 || editor->getHeight() != 1344)
        return 525;
    // A delayed host response must not permanently cap a larger display.
    Rectangle<float> clipped{0, 0, 1512, 847};
    ui.reconcileWindow(clipped);
    ui.reconcileWindow(editor->getLocalBounds().toFloat());
    ui.reconcileWindow(clipped);
    if (editor->getWidth() != 2400)
        return 526;
    ui.reconcileWindow(clipped);
    step(0);
    if (editor->getWidth() != 1512 || editor->getHeight() != 847)
        return 527;
    step(0, -1);
    if (editor->getWidth() != 1500)
        return 528;
    editor->setBoundsConstrained({0, 0, 1800, 1008});
    ui.reconcileWindow(editor->getLocalBounds().toFloat());
    step(0);
    if (editor->getWidth() != 2100)
        return 529;
    ui.applyWindowSpace({0, 0, 1280, 850});
    if (editor->getWidth() != 1280 || editor->getHeight() != 717)
        return 530;
    ui.applyWindowSpace({0, 0, 3000, 1600});
    editor->setSize(900, 504);
    std::cout << "PASS: Settings zoom, host clipping, border drag and monitor limits" << std::endl;
    tab(Face::soundTab);
    int oldString = p.sound[0];
    step(0);
    if (p.sound[0] != oldString + 1)
        return 506;
    MouseWheelDetails wheel{};
    wheel.deltaY = -.1f;
    auto a = ui.settingsControl(0).getCentre();
    editor->mouseWheelMove(mouse(a.x, a.y), wheel);
    if (p.sound[0] != oldString)
        return 507;
    auto &pedalDb = p.sound[Piano::pedalLevel];
    const int was = pedalDb.load();
    pedalDb = Piano::pedalReferenceDb;
    if (ui.settingsPage().rows[1].value != "0 dB")
        return 883;
    for (int n = 0; n < 20; ++n)
        step(1);
    if (ui.settingsPage().rows[1].value != "+18 dB" || pedalDb != 36)
        return 884;
    for (int n = 0; n < 44; ++n)
        step(1, -1);
    if (ui.settingsPage().rows[1].value != "-24 dB" || pedalDb != -6)
        return 885;
    pedalDb = was;
    click(828, 126);
    if (ui.settingsTab != Face::pedalsTab || ui.jack != 2)
        return 508;
    auto pedal = [&](int value) {
        AudioBuffer<float> audio(2, 128);
        MidiBuffer midi;
        midi.addEvent(MidiMessage::controllerEvent(1, 64, value), 0);
        const ScopedLock lock(p.getCallbackLock());
        p.processBlock(audio, midi);
    };
    step(7, -1);
    pedal(51);
    auto level = ui.settingsPage().rows[13];
    if (level.state != 51 || level.value != "51   /   0")
        return 519;
    step(7);
    pedal(64);
    if (ui.settingsPage().rows[13].value != "64   /   64")
        return 520;
    snapshot("Settings-monitor");
    pedal(0);
    step(7);
    if (p.pedals.v[Face::PS::sustainType] != 2 || !ui.settingsPage().rows[10].change)
        return 509;
    snapshot("Settings-scaled");
    editor->setSize(1200, 672);
    click(711, 124);
    step(0, -1);
    if (ui.settingsTab != Face::midiTab || p.globalChannel != 16)
        return 510;
    tab(Face::auxTab);
    step(1);
    if (!waitEdit() || !ui.edit.auxEnabled)
        return 511;
    tab(Face::externTab);
    step(7);
    if (!waitEdit() || ui.edit.ext.layers[0].msb != 0)
        return 512;
    click(902, 125);
    step(0);
    ui.settingsInput(ui.settingsControl(0).getCentre(), 1, true);
    step(1);
    if (p.output.gainDb != 7 || p.output.limiter || !ui.settingsPage().hint.contains("0 dBFS"))
        return 860;
    step(2);
    step(7);
    if (ui.settingsTab != Face::outputTab || !p.output.perProgram || !waitEdit() || ui.edit.outputs[0] != 1)
        return 513;
    snapshot("Settings-output-buses");
    if (OutputSettings::defaultsFile().existsAsFile())
        return 870;
    press(ui.settingsDefaultButton().getCentre());
    if (ui.flashTop != "Saved for new instances")
        return 871;
    p.getStateInformation(stored);
    step(1);
    step(0, -1);
    {
        auto fresh = std::make_unique<Piano>();
        if (fresh->output.gainDb != 7 || fresh->output.limiter || fresh->output.perProgram ||
            p.output.gainDb != 6 || !p.output.limiter)
            return 872;
        press(ui.settingsDefaultButton().getCentre());
        OutputSettings later;
        later.loadDefaults();
        if (later.gainDb != 6 || !later.limiter || fresh->output.gainDb != 7 || fresh->output.limiter)
            return 873;
        auto legacy = AudioProcessor::getXmlFromBinary(original.getData(), (int)original.getSize());
        legacy->removeAttribute("outputGainDb");
        legacy->removeAttribute("outputLimiter");
        MemoryBlock oldHost;
        AudioProcessor::copyXmlToBinary(*legacy, oldHost);
        fresh->setStateInformation(oldHost.getData(), (int)oldHost.getSize());
        if (fresh->output.gainDb != 0 || !fresh->output.limiter)
            return 874;
    }
    std::cout << "PASS: explicit output defaults, independent instances, routing isolation and legacy recall" << std::endl;
    if (!escape() || ui.view != 1)
        return 514;
    p.setStateInformation(stored.getData(), (int)stored.getSize());
    if (!waitEdit() || p.view != Face::settingsView || p.globalTranspose != -1 || ui.edit.outputs[0] != 1 ||
        p.output.gainDb != 7 || p.output.limiter)
        return 515;
    ui.timerCallback();
    if (ui.view != Face::settingsView)
        return 516;
    selectView(0);
    if (ui.view != 0)
        return 517;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit() || p.output.gainDb != 0 || !p.output.limiter)
        return 518;
    if (!OutputSettings::defaultsFile().deleteFile())
        return 875;
    selectView(before);
    std::cout << "PASS: Settings views, rear jacks, scaling, controls, Program edits and host recall" << std::endl;
}
