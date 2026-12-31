#define EMBER_PANEL_TEST 1
#include "plugin.cpp"
#include <iostream>
#include "smoke_stress.h"
#include "smoke_play.h"
#if JUCE_WINDOWS
#define NOGDI
#include <windows.h>
#include <psapi.h>
#endif
// Time the same toolbar action as the plugin, then force a complete frame
// immediately. This excludes display sync, the 30 Hz timer wait and audio I/O.
int timeSynthSwitches(Piano &p) {
    std::unique_ptr<AudioProcessorEditor> editor(p.createEditor());
    auto &face = *static_cast<Face *>(editor.get());
    auto folder = p.artistFolder();
    File files[] = {folder.getChildFile("Danny Lopez Signature Sound Bank/Voyage BA.ns4p"),
                    folder.getChildFile("Mr Klynik Signature Sound Bank/Synth Wav80.ns4p")};
    face.timerCallback();
    face.locateProgram();
    // Restrict arrow navigation to these two entries. Keep the full list for OLED lookup.
    face.indexedPrograms.clear();
    for (auto &f : files)
        face.indexedPrograms.add(f);
    auto frame = [&] {
        face.timerCallback();
        return editor->createComponentSnapshot(editor->getLocalBounds(), true);
    };
    frame();
    std::cout << "Program,iteration,ready_ms,frame_ms,total_ms" << std::endl;
    for (int i = 0; i < 22; i++) {
        auto &file = files[i % 2];
        int before = p.generation;
        auto now = [] { return Time::getMillisecondCounterHiRes(); };
        auto start = now();
        face.useToolbar(6);
        while (p.generation == before && now() - start < 10000)
            std::this_thread::yield();
        if (p.generation == before || p.currentPreset() != file.getFileNameWithoutExtension())
            return 108;
        double ready = now();
        auto image = frame();
        double end = now();
        if (!image.isValid() || face.generation != p.generation)
            return 109;
        std::cout << p.currentPreset() << "," << i / 2 << "," << ready - start << "," << end - ready << ","
                  << end - start << std::endl;
    }
    return 0;
}

int main(int argc, char **argv) {
    ScopedJuceInitialiser_GUI gui;
    TemporaryFile bankFile(".xml");
    Piano::testBankFile = bankFile.getFile();
    double initStart = Time::getMillisecondCounterHiRes();
    Piano p;
    if (p.sound[Piano::tonewheelMode] != 1 || p.sound[Piano::clickLevel] != 0 ||
        p.sound[Piano::pedalLevel] != Piano::pedalReferenceDb)
        return 191;
    p.prepareToPlay(48000, 256);
    struct NoteLevels {
        float heldPeak = 0, heldRms = 0, releasePeak = 0;
    };
    auto render = [&](int velocity) {
        p.reset();
        AudioBuffer<float> b(2, 256);
        MidiBuffer m;
        NoteLevels levels;
        double energy = 0;
        constexpr int gate = 60;
        for (int j = 0; j < 130; j++) {
            if (j == 0)
                m.addEvent(MidiMessage::noteOn(1, 60, (uint8)velocity), 32);
            if (j == gate)
                m.addEvent(MidiMessage::noteOff(1, 60), 1);
            p.processBlock(b, m);
            if (j == 0 && b.getMagnitude(0, 32) > 0.00001f)
                throw 1;
            for (int c = 0; c < 2; ++c) {
                const auto *channel = b.getReadPointer(c);
                for (int i = 0; i < 256; ++i) {
                    const auto x = channel[i];
                    if (!std::isfinite(x))
                        throw 2;
                    if (j < gate) {
                        energy += (double)x * x;
                        levels.heldPeak = jmax(levels.heldPeak, std::abs(x));
                    } else {
                        levels.releasePeak = jmax(levels.releasePeak, std::abs(x));
                    }
                }
            }
        }
        levels.heldRms = (float)std::sqrt(energy / (2 * gate * 256));
        const auto peak = jmax(levels.heldPeak, levels.releasePeak);
        std::cout << "velocity " << velocity << ", held peak " << levels.heldPeak << ", RMS "
                  << levels.heldRms << ", release peak " << levels.releasePeak << std::endl;
        if (!(peak > 0.00001f && peak < 1.1f))
            throw 2;
        return levels;
    };
    auto waitFor = [](Piano &instrument) {
        for (int i = 0; i < 3000 && instrument.busy(); ++i)
            Thread::sleep(10);
        auto title = instrument.currentPreset();
        if (instrument.busy() || !instrument.programReady() || title.startsWith("Load failed") ||
            title.startsWith("Edit failed")) {
            std::cerr << "Program not ready: " << title << std::endl;
            return false;
        }
        return true;
    };
    auto waitProgram = [&] { return waitFor(p); };
    const auto init = p.initProgram();
    if (!waitProgram() || p.artistPath() != init.getFullPathName() ||
        p.currentPreset() != (p.hasInit() ? "White Grand M" : "Init Tine") || p.scene != 0 ||
        p.layers[0] != 1 || p.layers[1] != 1 || p.artistPanel().kinds[0] != 7)
        return 101;
    std::cout << p.currentPreset() << " ready in " << Time::getMillisecondCounterHiRes() - initStart << " ms"
              << std::endl;
    if (argc == 4 && String(argv[1]) == "--play-bench")
        return play::run(p, waitFor, argv[2], String(argv[3]).getIntValue());
    if (argc == 2 && String(argv[1]) == "--make-stress")
        return stress::create(p, waitProgram);
    if (argc == 2 && String(argv[1]) == "--stress-loop")
        return stress::loop(p, waitProgram, [&](size_t i) { return em_held_counts(p.artist, i); });
    if ((argc == 2 || argc == 3) && String(argv[1]) == "--stress")
        return stress::run(p, waitProgram, argc == 3 ? String(argv[2]).getIntValue() : 128);
    if (argc == 2 && String(argv[1]) == "--synth-load")
        return timeSynthSwitches(p);
#if JUCE_WINDOWS
    if (argc == 2 && String(argv[1]) == "--library") {
        // Never point the picker test at real preferences or modify the source library.
        TemporaryFile config(".library");
        auto path = config.getFile().getFullPathName();
        if (!SetEnvironmentVariableW(L"EMBER_LIBRARY_CONFIG", path.toWideCharPointer()) ||
            SoundLibrary::preferences() != config.getFile())
            return 110;
        TemporaryFile temp;
        auto folder = temp.getFile();
        auto piano = folder.getChildFile("Piano Library");
        if (p.chooseLibrary(folder).wasOk() || config.getFile().existsAsFile() ||
            piano.createDirectory().failed())
            return 111;
        std::unique_ptr<AudioProcessorEditor> editor(p.createEditor());
        auto &lib = static_cast<Face *>(editor.get())->libraryView;
        using L = Face::Library;
        lib.open(L::artists);
        if (lib.hit(L::footer(2).getCentre()) != L::locateFolder)
            return 112;
        lib.folderPrompt(folder);
        lib.navigate(KeyPress(KeyPress::escapeKey));
        if (lib.pendingFolder != File{} || config.getFile().existsAsFile())
            return 113;
        lib.folderPrompt(folder);
        lib.navigate(KeyPress(KeyPress::returnKey));
        if (!waitProgram() || p.currentPreset() != "Init Tine" || p.library(0) != piano ||
            !lib.items.empty() || SoundLibrary::discover().root != folder)
            return 114;
        render(96);
        if (p.chooseLibrary(folder).failed() || p.busy())
            return 115;
        if (auto old = init.getParentDirectory().getParentDirectory().getParentDirectory();
            SoundLibrary::valid(old)) {
            lib.folderPrompt(old);
            lib.confirmFolder();
            if (!waitProgram() || p.artistPath() != init.getFullPathName() || SoundLibrary::discover().root != old)
                return 116;
            render(96);
        }
        piano.deleteFile();
        folder.deleteFile();
        std::cout << "Folder validation, cancel, switch, refresh, discovery and playback passed" << std::endl;
        return 0;
    }
#endif
    render(96);
#if JUCE_WINDOWS
    if (argc == 2 && String(argv[1]) == "--memory") {
        // Constrain only this test process. No change to host or system settings.
        auto file = p.artistFolder().getChildFile("Bryn Bliska Sound Bank/Arp City BB.ns4p");
        if (!p.hasInit() || !file.existsAsFile())
            return 70;
        auto job = CreateJobObjectW(nullptr, nullptr);
        PROCESS_MEMORY_COUNTERS_EX mem{};
        if (!job || !AssignProcessToJobObject(job, GetCurrentProcess()) ||
            !GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS *)&mem, sizeof(mem)))
            return 71;
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        limits.ProcessMemoryLimit = mem.PrivateUsage + (320ull << 20);
        if (!SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits, sizeof(limits)))
            return 72;
        MEMORYSTATUSEX status{};
        status.dwLength = sizeof(status);
        GlobalMemoryStatusEx(&status);
        std::cout << "Process headroom 320 MiB, system commit available (MiB) " << (status.ullAvailPageFile >> 20) << std::endl;
        auto before = p.generation.load();
        auto old = p.artistPath();
        if (p.openArtist(file).failed())
            return 73;
        for (int i = 0; i < 3000 && p.busy(); ++i)
            Thread::sleep(10);
        std::cout << p.currentPreset() << std::endl;
        if (p.busy() || !p.programReady() || p.generation != before || p.artistPath() != old ||
            p.currentPreset() != "Load failed / low memory")
            return 74;
        render(96);
        limits = {};
        if (!SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits, sizeof(limits)))
            return 75;
        CloseHandle(job);
        if (p.openArtist(file).failed() || !waitProgram() || p.currentPreset() != "Arp City BB")
            return 76;
        render(96);
        std::cout << "PASS: memory-limited load kept the original Program playable and retry succeeded"
                  << std::endl;
        return 0;
    }
#endif
    {
        struct TestHead final : AudioPlayHead {
            PositionInfo pos;
            Optional<PositionInfo> getPosition() const override { return pos; }
        } head;
        head.pos.setBpm(137.5);
        head.pos.setPpqPosition(-0.5);
        head.pos.setIsPlaying(true);
        p.setPlayHead(&head);
        AudioBuffer<float> b(2, 256);
        MidiBuffer m;
        p.processBlock(b, m);
        bool host = p.clockInfo == (1375u | 1u << 16);
        head.pos.setPpqPosition(8.);
        p.processBlock(b, m);
        p.setPlayHead(nullptr);
        if (!host || p.clockInfo != (1375u | 1u << 16 | 1u << 18))
            return 122;
        p.reset();
        m.addEvent(MidiMessage::midiStart(), 22);
        m.addEvent(MidiMessage::midiClock(), 47);
        for (int i = 0; i < 5; ++i) {
            if (i == 4)
                m.addEvent(MidiMessage::midiClock(), 23);
            p.processBlock(b, m);
        }
        if (p.clockInfo != (1200u | 2u << 16 | 1u << 18))
            return 123;
        m.addEvent(MidiMessage::midiStop(), 30);
        p.processBlock(b, m);
        if (p.clockInfo & (3u << 16))
            return 124;
        p.reset();
        std::cout << "PASS: host clock, PPQ locate and MIDI transport" << std::endl;
    }
    auto root = File::getCurrentWorkingDirectory();
    auto file = root.getSiblingFile("test-fixtures").getChildFile("White Grand S 6.3.npno");
    auto electric = file.getSiblingFile("Electric Grand Gerbstedt 5.3.npno");
    auto sample = file.getSiblingFile("Harmonica Multi_ST 4.1.nsmp4");
    AudioBuffer<float> block(2, 128);
    auto strike = [&](int cc, int key) {
        p.reset();
        AudioBuffer<float> b(2, 4096);
        MidiBuffer midi;
        midi.addEvent(MidiMessage::controllerEvent(1, 8, cc), 0);
        midi.addEvent(MidiMessage::noteOn(1, key, (uint8)105), 47);
        p.processBlock(b, midi);
        if (p.scene != (cc >= 64 ? 1 : 0) || b.getMagnitude(0, 47) > 1.e-6f)
            throw 12;
        return b;
    };
    std::unique_ptr<AudioProcessorEditor> editor(p.createEditor());

    auto &ui = *static_cast<Face *>(editor.get());
    auto snapshot = [&](String name) {
        auto snap = editor->createComponentSnapshot(editor->getLocalBounds(), true);
        // Inspect actual pixels away from the track centre. Hit testing by
        // itself cannot catch a double-scaled or missing control sprite.
        auto bright = [&](float x, float y) {
            return snap.getPixelAt(roundToInt(x), roundToInt(y)).getBrightness() > .55f;
        };
        if (name == "Organ-preview" &&
            (!bright((1708 + 18 - 1130) * 1200.f / 2260, 106 + (825 - 267) * 346.f / 652) ||
             !bright((1349 + 16 - 1130) * 1200.f / 2260, 106 + (396 - 267) * 346.f / 652)))
            throw 45;
        if (name == "Ember-preview" &&
            (!bright((1708 + 15 - 100) * 1200.f / 6200, 106 + (825 - 20) * 370.f / 1912) ||
             !bright(ui.artistTrack(0).getCentreX(), 52 + ui.mixerFaderY(0))))
            throw 46;
        if (!p.hasInit())
            return;
        FileOutputStream out(root.getChildFile(name + ".png"));
        out.setPosition(0);
        out.truncate();
        if (!PNGImageFormat().writeImageToStream(snap, out))
            throw 7;
    };
    auto mouse = [&](float x, float y) {
        Point<float> a(x * editor->getWidth() / 1200.f, (y + 52) * editor->getHeight() / 672.f);
        return MouseEvent(Desktop::getInstance().getMainMouseSource(), a, ModifierKeys::leftButtonModifier,
                          1.f, 0, 0, 0, 0, editor.get(), editor.get(), Time(), a, Time(), 1, false);
    };
    auto click = [&](float x, float y) {
        auto e = mouse(x, y);
        editor->mouseDown(e);
        editor->mouseUp(e);
    };
    auto waitEdit = [&] {
        if (!waitProgram())
            return false;
        ui.syncEditor();
        return true;
    };
    auto selectView = [&](int index) {
        auto point = ui.toolbar(index).getCentre();
        click(point.x, point.y - 52);
    };
    auto *drop = dynamic_cast<FileDragAndDropTarget *>(editor.get());
    if (!drop || !drop->isInterestedInFileDrag({sample.getFullPathName()}) ||
        !drop->isInterestedInFileDrag({file.getFullPathName()}))
        return 21;

#include "smoke_import.h"
#include "smoke_favorites.h"
#include "smoke_studio.h"
#include "smoke_studio_edit.h"
#include "smoke_global_fx.h"
#include "smoke_mixer.h"
#include "smoke_programs.h"
#include "smoke_controls.h"
#include "smoke_midi.h"
#include "smoke_extern_arp.h"
#include "smoke_system.h"
#include "smoke_settings.h"
#include "smoke_learn.h"
#include "smoke_pedals.h"
#include "smoke_library.h"
#include "smoke_layers.h"
#include "smoke_part_pc.h"
#include "smoke_factory.h"
#include "smoke_groups.h"
#include "smoke_clav.h"
#include "smoke_automation.h"
#include "smoke_outputs.h"

    // No preset selection or external bank should be needed to edit a silent layer.
    ui.syncEditor();
    int cutoffBefore = ui.synV(213, 7);
    auto cutoffPos = Point<float>(ui.centres[183][0], ui.centres[183][1]).transformedBy(ui.projection());
    MouseWheelDetails wheel{};
    wheel.deltaY = -.1f;
    editor->mouseWheelMove(mouse(cutoffPos.x, cutoffPos.y), wheel);
    if (!waitEdit() || ui.synV(213, 7) != cutoffBefore - 1 || p.layers[0] != 1)
        return 115;
    for (int i = 1; i < 7; ++i) {
        auto pos = ui.artistBox(i).getCentre();
        click(pos.x, pos.y);
        if (!waitEdit() || !p.artistPanel().kinds[i] || p.layers[0] != (2 << i) - 1 || p.layers[1] != 1 ||
            ui.editRead(516 * 8 + 213, 7) != cutoffBefore - 1) {
            std::cerr << "Failed adding layer " << i << ", scene mask " << p.layers[0] << std::endl;
            return 116;
        }
    }
    p.layers[0] = 4;
    render(102);
    MemoryBlock initState;
    p.getStateInformation(initState);
    auto initXml = AudioProcessor::getXmlFromBinary(initState.getData(), (int)initState.getSize());
    if (!initXml || !initXml->hasAttribute("artistPanel") || !initXml->hasAttribute("editDelta") ||
        initXml->hasAttribute("file") || initXml->hasAttribute("fileS") || initXml->hasAttribute("levelA"))
        return 117;
    // The remaining tests import separately licensed files.
    if (argc == 2 && String(argv[1]) == "--ci") {
        if (p.hasInit())
            return 850;
        p.setStateInformation(initState.getData(), (int)initState.getSize());
        if (!waitEdit() || p.layers[0] != 4 || ui.synV(213, 7) != cutoffBefore - 1)
            return 851;
        render(105);
        std::cout << "PASS: offline Init, seven layers, Program state and playback" << std::endl;
        return 0;
    }
    // Explicit layer drop must not redirect a sample to the focused layer.
    auto synB = ui.artistBox(5).getCentre();
    drop->filesDropped({sample.getFullPathName()}, roundToInt(synB.x), roundToInt(synB.y + 52));
    if (!waitImport() || !waitEdit() || !ui.pianoFile(5).hasIdenticalContentTo(sample) || p.artistPanel().kinds[2] == 8 || p.layers[0] != 36 ||
        p.layers[1] != 1)
        return 118;
    // Existing sessions without these attributes keep their original Clean / Normal.
    initXml->removeAttribute("acoustic9");
    initXml->removeAttribute("acoustic10");
    initXml->setAttribute("acoustic1", 6);
    MemoryBlock oldSound;
    AudioProcessor::copyXmlToBinary(*initXml, oldSound);
    p.sound[Piano::clickLevel] = 1;
    p.setStateInformation(oldSound.getData(), (int)oldSound.getSize());
    if (p.sound[Piano::tonewheelMode] != 0 || p.sound[Piano::clickLevel] != 0 ||
        p.sound[Piano::pedalLevel] != 6 || ui.soundValue(Piano::pedalLevel, 6) != "-12 dB")
        return 192;
    p.resetSound();
    if (p.sound[Piano::tonewheelMode] != 1 || p.sound[Piano::clickLevel] != 0)
        return 193;
    if (!waitEdit() || p.layers[0] != 4 || ui.synV(213, 7) != cutoffBefore - 1 || ui.pianoFile(5) != File{})
        return 119;
    if (p.openArtist(init).failed() || !waitEdit() || ui.synV(213, 7) != cutoffBefore)
        return 120;
    std::cout << "PASS: fresh Init edits, seven layers, targeted drop, Program-only state" << std::endl;

    // Adding a previously unused layer must also give it a playable source.
    const int masks[] = {1, 3, 5, 8, 13, 4};
    auto combine = [&](int index) {
        int scene = p.scene, other = p.layers[1 - scene];
        auto path = p.artistPath();
        p.selectPreset(index);
        return waitEdit() && p.presetIndex == index && p.artistPath() == path && p.scene == scene &&
               p.layers[scene] == masks[index] && p.layers[1 - scene] == other;
    };
    if (!combine(1) || p.artistPanel().kinds[1] != 7 || !combine(5) || p.artistPanel().kinds[2] != 8)
        return 51;
    render(105);
    if (p.openArtist(init).failed() || !waitEdit() || p.layers[0] != 1 || p.artistPanel().kinds[2])
        return 52;

    // Drop on the keybed instead of a specific mixer strip. Both operations
    // edit the current Program and leave the other sound and scene intact.
    drop->filesDropped({sample.getFullPathName()}, 900, 420);
    if (!waitImport() || !waitEdit() || p.artistPath() != init.getFullPathName() || p.layers[0] != 5 || p.layers[1] != 1 ||
        p.artistPanel().kinds[2] != 8 || !ui.pianoFile(2).hasIdenticalContentTo(sample))
        return 22;
    drop->filesDropped({file.getFullPathName()}, 900, 420);
    if (!waitImport() || !waitEdit() || p.artistPath() != init.getFullPathName() || p.layers[0] != 5 || p.layers[1] != 1 ||
        !ui.pianoFile(0).hasIdenticalContentTo(file) || !ui.pianoFile(2).hasIdenticalContentTo(sample))
        return 25;
    for (int index = 0; index < 6; ++index) {
        if (!combine(index) || !ui.pianoFile(0).hasIdenticalContentTo(file) || !ui.pianoFile(2).hasIdenticalContentTo(sample))
            return 39;
        if (index == 0) {
            // Both note-offs use the same release velocity. Their mechanical
            // sample can peak above a soft held note, independently of attack.
            const auto soft = render(35), hard = render(118);
            if (soft.heldRms <= 0.00001f || hard.heldPeak < soft.heldPeak * 2 ||
                hard.heldRms < soft.heldRms * 2 || jmin(soft.releasePeak, hard.releasePeak) <= 0.00001f)
                return 4;
        }
        if (index == 4) {
            if (p.artistPanel().split[1] != 60)
                return 29;
            p.layers[0] = 1;
            if (strike(0, 59).getMagnitude(0, 4096) > 1.e-6f || strike(0, 60).getMagnitude(0, 4096) < .001f)
                return 15;
            p.layers[0] = 4;
            if (strike(0, 55).getMagnitude(0, 4096) < .001f || strike(0, 60).getMagnitude(0, 4096) > 1.e-6f)
                return 23;
            p.layers[0] = 13;
        }
    }
    if (strike(0, 60).getMagnitude(0, 4096) < .001f)
        return 53;
    snapshot("Sample-preview");
    std::cout << "PASS: Init sources, keybed drops, six combinations and C4 split" << std::endl;

    TemporaryFile preset(root.getNonexistentChildFile("Trio roundtrip", ".emberpreset"));
    XmlElement legacy("Ember");
    legacy.setAttribute("version", 1);
    legacy.setAttribute("first", 1);
    legacy.setAttribute("second", 2);
    legacy.setAttribute("file", file.getFullPathName());
    legacy.setAttribute("fileB", electric.getFullPathName());
    legacy.setAttribute("fileS", sample.getFullPathName());
    if (!legacy.writeTo(preset.getFile()) || p.openPreset(preset.getFile()).failed() || !waitEdit() ||
        p.scene != 0 || p.layers[0] != 1 || p.layers[1] != 2 || ui.pianoFile(0) != file ||
        ui.pianoFile(1) != electric || ui.pianoFile(2) != sample)
        return 11;
    // Older sessions stored splits, pedal options and sample mode outside
    // the Program body. Verify conversion to the corresponding edit fields.
    legacy.setAttribute("split", 5);
    legacy.setAttribute("fade", 1);
    legacy.setAttribute("pedalA", false);
    legacy.setAttribute("sampleMode", 2);
    legacy.setAttribute("oneShot", true);
    if (!legacy.writeTo(preset.getFile()) || p.openPreset(preset.getFile()).failed() || !waitEdit() ||
        p.artistPanel().split[1] != 60 || ui.editRead(198 * 8 + 53, 1) ||
        ui.editRead(516 * 8 + 117, 2) != 3 || !ui.editRead(516 * 8 + 347, 1) ||
        strike(0, 59).getMagnitude(0, 4096) < .0001f || strike(0, 53).getMagnitude(0, 4096) > 1.e-6f)
        return 16;
    legacy.setAttribute("split", 0);
    legacy.setAttribute("oneShot", false);
    legacy.setAttribute("sampleMode", 0);
    if (!legacy.writeTo(preset.getFile()) || p.openPreset(preset.getFile()).failed() || !waitEdit() ||
        p.artistPanel().split[1] || ui.editRead(516 * 8 + 347, 1))
        return 24;
    // Let the volume ramp settle in both banks before comparing the sum.
    AudioBuffer<float> silence(2, 4096);
    MidiBuffer empty;
    p.processBlock(silence, empty);
    auto onlyA = strike(0, 60), onlyB = strike(127, 60);
    p.layers[1] = 3;
    auto both = strike(127, 60);
    for (int ch = 0; ch < 2; ++ch) {
        if (onlyB.getMagnitude(ch, 0, 4096) < .001f || onlyA.getMagnitude(ch, 0, 4096) < .001f)
            return 13;
        both.addFrom(ch, 0, onlyA, ch, 0, 4096, -1);
        both.addFrom(ch, 0, onlyB, ch, 0, 4096, -1);
        if (both.getMagnitude(ch, 0, 4096) > .0001f)
            return 14;
    }
    p.level(1) = 55;
    MemoryBlock dual;
    p.getStateInformation(dual);
    *p.knobs[0] = .04f;
    p.scene = 0;
    p.level(1) = 100;
    p.layers[1] = 1;
    // Supersede a pending Init while processing live MIDI.
    if (p.openArtist(init).failed())
        return 17;
    p.setStateInformation(dual.getData(), (int)dual.getSize());
    MidiBuffer seq;
    seq.addEvent(MidiMessage::noteOn(1, 60, (uint8)118), 0);
    for (int i = 0; i < 3000 && p.busy(); ++i) {
        {
            const ScopedLock audio(p.getCallbackLock());
            p.processBlock(block, seq);
        }
        Thread::sleep(1);
    }
    if (!waitEdit() || p.scene != 1 || p.level(1) != 55 || p.layers[1] != 3 || ui.pianoFile(1) != electric ||
        std::abs(p.knobs[0]->get() - .68f) > .0001f)
        return 18;
    std::cout << "PASS: legacy import, stereo A+B, CC8, dual restore, 4096 frames" << std::endl;
    if (!combine(3) || p.artistPanel().kinds[3] != 1)
        return 50;
    if (strike(127, 55).getMagnitude(0, 4096) < .001f || strike(127, 79).getMagnitude(0, 4096) < .001f)
        return 26;
    for (auto &bar : p.bars)
        bar = 0;
    if (strike(127, 55).getMagnitude(0, 4096) > 1.e-6f)
        return 27;
    MidiBuffer controls;
    for (auto pair :
         {std::pair{13, 92}, {43, 89}, {16, 127}, {17, 127}, {18, 127}, {24, 48}, {108, 127}, {110, 58}})
        controls.addEvent(MidiMessage::controllerEvent(1, pair.first, pair.second), 0);
    p.processBlock(block, controls);
    if (p.level(3) != 72 || p.level(2) != 70 || p.rotary != 2 || p.drive != 58 || p.bars[8] != 3)
        return 28;
    if (!combine(4) || p.artistPanel().split[1] != 60)
        return 40;
    p.sound[0] = -4;
    p.sound[5] = 1;
    p.sound[Piano::tonewheelMode] = 2;
    p.sound[Piano::clickLevel] = 1;
    MemoryBlock trio;
    p.getStateInformation(trio);
    p.resetSound();
    p.level(3) = 0;
    p.level(2) = 0;
    p.bars[8] = 0;
    p.rotary = 0;
    p.drive = 0;
    p.layers[1] = 0;
    p.setStateInformation(trio.getData(), (int)trio.getSize());
    if (!waitEdit() || ui.pianoFile(0) != file || ui.pianoFile(1) != electric || ui.pianoFile(2) != sample ||
        p.presetIndex != 4 || p.layers[1] != 13 || p.level(3) != 72 || p.level(2) != 70 || p.rotary != 2 ||
        p.drive != 58 || p.bars[8] != 3 || p.artistPanel().split[1] != 60 ||
        p.sound[0] != -4 || p.sound[5] != 1 || p.sound[Piano::tonewheelMode] != 2 ||
        p.sound[Piano::clickLevel] != 1)
        return 30;
    std::cout << "PASS: B3, rotary, drawbar CCs, trio restore, tonewheel/click settings" << std::endl;
    strike(127, 60);
    snapshot("Ember-preview");
    selectView(1);
    if (p.view != 1)
        return 31;
    snapshot("Organ-preview");
#include "stage_map.h"
    for (int view : {1, 0}) {
        selectView(view);
        if (p.view != view)
            return 32;
        for (int w : {840, 1200, 1800}) {
            editor->setSize(w, w * 672 / 1200);
            for (int i = 0; i < 88; i++) {
                auto &k = keyBounds[i];
                float x = k[0] + k[2] * .5f, y = k[1] + k[3] * .86f;
                auto e = mouse(view ? (x - 200) * .2f : (x - 100) * 1200 / 6200,
                               view ? 424 + (y - 940) * .2f : 54 + (y - 20) * 370 / 1912);
                editor->mouseDown(e);
                if (!p.keyboard.isNoteOn(1, i + 21))
                    return 33;
                editor->mouseUp(e);
                if (p.keyboard.isNoteOn(1, i + 21))
                    return 34;
            }
            for (int i = 0; i < 9; ++i) {
                auto at = [&](int value) {
                    float x = centres[88 + i][0], y = 665 + 20 * value;
                    return mouse(view ? (x - 1130) * 1200 / 2260 : (x - 100) * 1200 / 6200,
                                 view ? 54 + (y - 267) * 346 / 652 : 54 + (y - 20) * 370 / 1912);
                };
                p.bars[i] = 4;
                editor->mouseDown(at(6));
                if (p.bars[i] != 4)
                    return 43;
                editor->mouseDrag(at(5));
                if (p.bars[i] != 3)
                    return 44;
                editor->mouseUp(at(5));
                p.bars[i] = 0;
                editor->mouseDown(at(0));
                for (int j = 0; j <= 8; ++j) {
                    editor->mouseDrag(at(j));
                    if (p.bars[i] != j || ui.drawbarLights(i, j) != (1 << j) - 1)
                        return 35;
                }
                editor->mouseUp(at(8));
                p.bars[i] = (i < 3 ? 8 : i == 8 ? 3 : 0);
            }
        }
        editor->setSize(1200, 672);
    }
    if (!waitEdit() || p.view != 0 || p.layers[1] != 13 || p.bars[8] != 3)
        return 37;
    std::cout << "PASS: 88 keys and all 9 drawbars at 9 positions in both views, 3 sizes" << std::endl;
    if (p.savePreset(preset.getFile()).failed())
        return 38;
    if (!combine(0) || p.artistPanel().split[1] != 0)
        return 36;
    p.bars[0] = 0;
    p.drive = 1;
    p.view = 1;
    p.octaveLabels = true;
    p.sound[0] = 3;
    p.sound[5] = 0;
    p.sound[Piano::tonewheelMode] = 0;
    p.sound[Piano::clickLevel] = 0;
    drop->filesDropped({preset.getFile().getFullPathName()}, 120, 20);
    if (!waitEdit() || ui.pianoFile(0) != file || ui.pianoFile(1) != electric || ui.pianoFile(2) != sample ||
        p.layers[1] != 13 || p.bars[0] != 8 || p.drive != 58 || p.view != 1 || !p.octaveLabels ||
        p.sound[0] != 3 || p.sound[5] != 0 || p.sound[Piano::tonewheelMode] != 0 ||
        p.sound[Piano::clickLevel] != 0)
        return 41;
    p.sound[Piano::tonewheelMode] = 1;
    if (!preset.getFile().replaceWithText("<bad/>") || p.openPreset(preset.getFile()).wasOk() ||
        p.drive != 58)
        return 42;
    std::cout << "PASS: local preset roundtrip, UI preferences, bad preset" << std::endl;
    selectView(0);
    if (!combine(1))
        return 8;
    render(118);
    MidiBuffer levels;
    levels.addEvent(MidiMessage::controllerEvent(1, 34, 64), 0);
    levels.addEvent(MidiMessage::controllerEvent(1, 63, 127), 0);
    p.processBlock(block, levels);
    if (p.level(0) != 50 || p.level(1) != 100)
        return 19;
    p.reset();
    MidiBuffer chord;
    for (int i = 21; i <= 108; ++i)
        chord.addEvent(MidiMessage::noteOn(1, i, (uint8)127), 0);
    AudioBuffer<float> loud(2, 8192);
    p.processBlock(loud, chord);
    const auto peak = loud.getMagnitude(0, 8192);
    std::cout << "88-key A+B peak " << peak << std::endl;
    if (!(peak > .1f && peak < 1.f))
        return 20;
    if (p.hasInit()) {
        auto &panel = ui;
        p.openArtist(p.initProgram());
        if (!waitProgram())
            return 102;
        panel.syncEditor();
        if (auto m = panel.pianoMeta(0); m.type != 0 || !m.v6 || !m.resonance || panel.pianoMeta(1).type >= 0)
            return 112;
        panel.view = p.view = 1;
        p.scroll = 5200;
        snapshot("Init-preview");
        if (panel.faderLights(0, 100) != 4095 || panel.drawbarLights(1, 3) != 7)
            return 103;
        panel.assignMorph = 0;
        panel.editWrite(1493, 8, 0);
        if (panel.faderLights(0, 100) != 0)
            return 104;
        panel.assignMorph = -1;
        p.morph[0] = 127;
        if (panel.faderLights(0, 100) != 0)
            return 105;
        p.morph[0] = 0;
        panel.editWrite(1493, 8, 127);
        panel.pending = false;
        p.scroll = 0;
        panel.view = p.view = 0;
        for (int id = 97; id < 232; ++id) {
            if (!panel.isDial(id))
                continue;
            float old = panel.dialAngle(id);
            int oldFrame = panel.panelFrame(id);
            if (id == 141)
                panel.programDial = Face::ProgramDial::clock;
            if (id == 127)
                panel.localPianos.add(panel.pianoFile(0)); // Browse the current file only.
            {
                auto pos = Point<float>(panel.centres[id][0], panel.centres[id][1])
                               .transformedBy(panel.projection());
                MouseWheelDetails d{};
                d.deltaY = old > 0 ? -.1f : .1f;
                for (int i = 0; i < 6 && oldFrame == panel.panelFrame(id); ++i)
                    editor->mouseWheelMove(mouse(pos.x, pos.y), d);
            }
            if (oldFrame < 0 || oldFrame == panel.panelFrame(id)) {
                std::cout << "Stuck dial " << id << std::endl;
                return 106;
            }
        }
        // Check the visible white pointers on the actual composited skin.
        panel.view = p.view = 1;
        for (int scroll : {0, 10000}) {
            p.scroll = scroll;
            auto frame = editor->createComponentSnapshot(editor->getLocalBounds(), true);
            for (int id = 97; id < 232; ++id) {
                if (!panel.isDial(id))
                    continue;
                auto c = Point<float>(panel.centres[id][0], panel.centres[id][1])
                             .transformedBy(panel.projection());
                if (c.x < 20 || c.x > 1180)
                    continue;
                auto brightness = [&](float angle) {
                    float high = 0;
                    for (int r = 6; r <= 12; ++r)
                        high = jmax(high, frame
                                              .getPixelAt((int)(c.x + r * std::sin(angle)),
                                                          (int)(c.y + 52 - r * std::cos(angle)))
                                              .getBrightness());
                    return high;
                };
                float old = panel.dialAngle(id);
                if (brightness(old) < .55f || (std::abs(old) > .7f && brightness(0) > .55f)) {
                    std::cerr << "Pointer mismatch " << id << " angle " << old << std::endl;
                    return 113;
                }
                if (id == 183) {
                    auto down = mouse(c.x, c.y);
                    editor->mouseDown(down);
                    auto up = down.withNewPosition(down.position.translated(0, 70));
                    editor->mouseDrag(up);
                    editor->mouseUp(up);
                    if (panel.dialAngle(id) >= old - 1.f)
                        return 114;
                }
            }
        }
        p.scroll = 0;
        panel.view = p.view = 0;
        if (!waitEdit())
            return 107;
        panel.exitProgramUI();
        panel.syncEditor();
        panel.focusLayer(3);
        auto button = [&](int id) {
            auto pos = Point<float>(panel.centres[id][0], panel.centres[id][1])
                           .transformedBy(panel.projection());
            click(pos.x, pos.y);
        };
        int kbs = panel.editRead(75, 2);
        button(135);
        button(146);
        if (!waitEdit() || panel.editRead(75, 2) != (kbs + 1) % 3)
            return 125;
        button(158);
        button(158);
        button(135);
        if (!waitEdit() || !p.tapEnabled)
            return 126;
        {
            MidiBuffer midi;
            AudioBuffer<float> audio(2, 256);
            for (int i = 0; i < 338; ++i) {
                for (int k = 0; k < 4; ++k) {
                    int offset = 7 + k * 28800 - i * 256;
                    if (offset >= 0 && offset < 256) {
                        midi.addEvent(MidiMessage::controllerEvent(1, 84, 127), offset);
                        midi.addEvent(MidiMessage::controllerEvent(1, 84, 127), offset + 1);
                        midi.addEvent(MidiMessage::controllerEvent(1, 84, 0), offset + 2);
                    }
                }
                p.processBlock(audio, midi);
                if (i < 337 && p.pedalBpm)
                    return 127;
            }
            if (p.pedalBpm != 100 || (p.clockInfo.load() & 65535) != 1000)
                return 128;
        }
        button(158);
        panel.focusLayer(0);
        button(158);
        button(122);
        if (!waitEdit() || !panel.editRead(198 * 8 + 54, 1))
            return 119;
        panel.focusLayer(3);
        for (int id : {113, 99}) {
            button(158);
            button(id);
            if (!waitEdit())
                return 115;
        }
        panel.focusLayer(4);
        if (panel.edit.organOptions != 7 || !panel.editRead(512, 1) ||
            !panel.polyPercussion(0) || !panel.polyPercussion(1))
            return 116;
        panel.focusLayer(3);
        button(131);
        button(101);
        if (!waitEdit() || panel.edit.organOptions != 15)
            return 120;
        button(131);
        panel.editWrite(516 * 8 + 220, 8, 170);
        panel.commitPatch();
        if (!waitEdit())
            return 129;
        button(157);
        button(131);
        button(158);
        button(157);
        button(132);
        if (!waitEdit() || panel.edit.organOptions != 31 || !panel.hasMorphSource(1) ||
            panel.editRead(516 * 8 + 228, 8) != 170)
            return 130;
        button(158);
        button(132);
        if (!waitEdit() || panel.edit.organOptions != 15 || panel.hasMorphSource(1) ||
            panel.editRead(516 * 8 + 228, 8) != 127)
            return 131;
        p.level(0) = 46;
        if (p.savePreset(preset.getFile()).failed())
            return 110;
        button(158);
        button(131);
        if (!waitEdit() || panel.edit.organOptions != 7)
            return 121;
        button(158);
        button(99);
        if (!waitEdit() || panel.edit.organOptions != 3)
            return 117;
        p.level(0) = 80;
        if (p.openPreset(preset.getFile()).failed() || !waitProgram() || p.level(0) != 46 ||
            p.artistPath() != p.initProgram().getFullPathName())
            return 111;
        panel.syncEditor();
        if (panel.edit.organOptions != 15 || !panel.editRead(512, 1))
            return 118;
        if (!panel.edit.pedalTap || panel.programTempo() != 100 || panel.editRead(75, 2) != (kbs + 1) % 3)
            return 132;
        button(135);
        panel.turnProgramDial(2);
        panel.commitPatch();
        if (!waitEdit() || panel.programTempo() != 102)
            return 133;
        button(158);
        std::cout << "PASS: KBS, pedal tap and Morph copy/clear" << std::endl;
        std::cout << "PASS: Pedal Noise, B3 Poly, Close Mic, rotary Morph and preset recall" << std::endl;
        *p.knobs[0] = .68f;
        std::cout << "PASS: Init panel dials, fader and drawbar lights" << std::endl;
    }
    auto bank = p.artistFolder().getChildFile("Mr Klynik Signature Sound Bank");
    if (bank.isDirectory()) {
        if (p.openPreset(bank.getChildFile("Klynik LaWorship.ns4p")).failed() || !waitEdit())
            return 60;
        if (p.layers[0] != 37 || p.artistPanel().kinds[5] != 8)
            return 61;
        render(110);
        p.level(5) = 33;
        p.scene = 1;
        MemoryBlock state;
        p.getStateInformation(state);
        if (!combine(0))
            return 62;
        p.setStateInformation(state.getData(), (int)state.getSize());
        if (!waitEdit() || p.level(5) != 33 || p.scene != 1)
            return 63;
        p.scene = 0;
        strike(0, 60);
        snapshot("Artist-preview");
        click(406, 26);
        if (p.morph[0] < 60 || p.morph[0] > 80)
            return 66;
        click(285, 26);
        if (p.scene != 1)
            return 67;
        auto synthSwitch = ui.artistBox(5).getCentre();
        click(synthSwitch.x, synthSwitch.y);
        if (!(p.layers[1].load() & 32))
            return 68;
        auto synthTrack = ui.artistTrack(5);
        click(synthTrack.getCentreX(), synthTrack.getBottom() - synthTrack.getHeight() * .45f);
        if (p.level(5) < 40 || p.level(5) > 50)
            return 69;
        if (p.openPreset(bank.getChildFile("Klynikbassmood.ns4p")).failed() || !waitEdit())
            return 64;
        render(104);
        if (p.openPreset(bank.getChildFile("unknown.ns4p")).wasOk() || !p.programReady())
            return 65;
        auto dark = p.artistFolder().getChildFile("Christian Almiron Sound Bank/Dark Matters Xtn.ns4p");
        if (p.openPreset(dark).failed() || !waitEdit())
            return 70;
        auto silent = strike(0, 60);
        if (silent.getMagnitude(0, 4096) > 1e-6f)
            return 71;
        MidiBuffer wheel;
        wheel.addEvent(MidiMessage::controllerEvent(1, 1, 127), 0);
        p.processBlock(silent, wheel);
        if (silent.getMagnitude(0, 4096) < 1e-5f)
            return 72;
        auto full = p.artistFolder().getChildFile("Bryn Bliska Sound Bank/Arp City BB.ns4p");
        if (p.openPreset(full).failed() || !waitEdit() || p.layers[0] != 127)
            return 73;
        p.mixerVisible = true;
        render(110);
        ui.mixerMeters();
        p.mixerVisible = false;
        snapshot("Seven-preview");
        auto &face = ui;
        auto atControl = [&](int id) {
            return Point<float>(face.centres[id][0], face.centres[id][1]).transformedBy(face.projection());
        };
        auto press = [&](int id) {
            auto c = atControl(id);
            click(c.x, c.y);
        };
        auto turnDial = [&](int id, int sign) {
            auto c = atControl(id);
            MouseWheelDetails d{};
            d.deltaY = .1f * sign;
            editor->mouseWheelMove(mouse(c.x, c.y), d);
        };
        auto applied = [&](int rev) {
            if (!waitEdit() || rev == p.revision)
                throw 80;
        };
        auto verifyCentres = [&] {
            for (int id = 88; id < 232; id++) {
                auto pos = atControl(id);
                if (pos.x >= 0 && pos.x < 1200 && face.hardwareAt(pos) != id) {
                    std::cerr << "Control " << id << " hit " << face.hardwareAt(pos) << std::endl;
                    throw 81;
                }
            }
        };
        verifyCentres();
        selectView(1);
        if (face.view != 1)
            return 82;
        verifyCentres();
        auto key = face.keyArea(50);
        auto a = mouse(170, 412);
        editor->mouseDown(a);
        editor->mouseDrag(mouse(1100, 412));
        editor->mouseUp(a);
        if (p.scroll != 10000 || face.keyArea(50) != key)
            return 83;
        verifyCentres();
        press(161);
        press(177);
        if (face.synPage != 177)
            return 84;
        int cutoff = face.synV(213, 7), rev = p.revision;
        turnDial(183, cutoff > 0 ? -1 : 1);
        applied(rev);
        if (std::abs(face.synV(213, 7) - cutoff) != 1)
            return 85;
        press(178);
        if (face.synPage != 178)
            return 86;
        for (int note : {48, 55, 60, 63, 67, 70})
            p.lights[note] = true;
        snapshot("Synth-preview");
        rev = p.revision;
        press(199);
        applied(rev);
        if (face.editRead(347, 1))
            return 87;
        rev = p.revision;
        int mix = face.fxRead(364, 7);
        turnDial(217, mix > 0 ? -1 : 1);
        applied(rev);
        if (std::abs(face.fxRead(364, 7) - mix) != 1)
            return 88;
        click(14, 412);
        if (p.scroll != 0)
            return 89;
        press(106);
        if (face.orgLayer != 1 || face.focused != 4)
            return 90;
        rev = p.revision;
        int model = face.editRead(99 * 8 + 9, 3);
        press(110);
        applied(rev);
        if (model == face.editRead(99 * 8 + 9, 3))
            return 91;
        press(119);
        rev = p.revision;
        int touch = face.editRead(198 * 8 + 55, 2);
        press(124);
        applied(rev);
        if (touch == face.editRead(198 * 8 + 55, 2))
            return 92;
        press(154);
        snapshot("Panel-preview");
        // A latched wheel assignment edits the offset, not the base dial.
        press(131);
        click(1188, 412);
        int freq = face.synV(213, 7), offset = face.synV(220, 8);
        int direction = freq + offset - 127 > 0 ? -1 : 1;
        rev = p.revision;
        turnDial(183, direction);
        applied(rev);
        if (face.synV(213, 7) != freq || face.synV(220, 8) == offset)
            return 96;
        press(203);
        if (face.assignMorph != -1)
            return 97;
        rev = p.revision;
        press(203);
        press(176);
        applied(rev);
        if (face.latch)
            return 98;
        // Program and synth screens together at a partial scroll position.
        p.scroll = 5500;
        press(154);
        press(176);
        snapshot("Screens-preview");
        MemoryBlock edited;
        p.getStateInformation(edited);
        auto before = face.edit;
        p.setStateInformation(edited.getData(), (int)edited.getSize());
        if (!waitEdit())
            return 93;
        if (p.scroll != 5500 || std::memcmp(before.io.delta, face.edit.io.delta, 824) != 0 ||
            face.editRead(347, 1))
            return 94;
        rev = p.revision;
        face.chooseSound(2, sample);
        applied(rev);
        if (p.artistPanel().kinds[2] != 8 || face.pianoFile(2) != sample)
            return 95;
        p.scroll = 0;
        selectView(0);
        std::cout << "PASS: 144 model controls, scroll, OLED, layers, FX bypass, program edits, sample swap"
                  << std::endl;
        auto wave = p.artistFolder().getChildFile("Brandon Coleman Sound Bank/VibraFlare BC.ns4p");
        if (p.openPreset(wave).failed() || !waitEdit())
            return 74;
        auto os = p.artistFolder().getParentDirectory().getChildFile("OS/Update Nord Stage 4 OS v1.68.zip");
        if (p.artistPanel().kinds[2] != (os.existsAsFile() ? 13 + 32 : 12))
            return 75;
        snapshot("Wave-preview");
        p.layers[0] = 4;
        p.scene = 0;
        render(110);
        std::cout << "PASS: artist seven layers, morph, scene, restore, missing file" << std::endl;
    }
    std::cout << "PASS: processor, MIDI, state, UI, invalid-file fallback" << std::endl;
    return 0;
}
