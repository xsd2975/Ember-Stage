// Manual performance fixture. Generate once and reopen the same two files in
// FL Studio and in --stress. No factory audio is copied into the fixture.
#include <bit>
#include <chrono>
#include <span>
extern "C" uint32 em_held_counts(const Artist *, size_t);
namespace stress {
constexpr int ppq = 96, sectionTicks = 8 * ppq, rate = 48000;
constexpr int sections = 8, frames = rate * 4;
inline File fixture(const char *extension) {
    return File::getCurrentWorkingDirectory().getChildFile(String("Ember Stress 01") + extension);
}

static bool writeMidi(const File &file) {
    MidiMessageSequence seq;
    seq.addEvent(MidiMessage::tempoMetaEvent(500000));
    // 4/4, 24 MIDI clocks per metronome tick, 8 notated 32nds per quarter.
    const uint8 signature[] = {0xff, 0x58, 4, 4, 2, 24, 8};
    seq.addEvent(MidiMessage(signature, sizeof(signature)));
    auto note = [&](int start, int length, int key, int velocity) {
        seq.addEvent(MidiMessage::noteOn(1, key, (uint8)velocity), start);
        seq.addEvent(MidiMessage::noteOff(1, key), start + length);
    };
    // Note-only workload. Works even when a DAW drops CC lanes on import.
    constexpr int keys[] = {1, 4, 8, 16, 32, 88};
    for (int i = 0; i < 6; ++i) {
        const int n = keys[i];
        for (int j = 0; j < n; ++j) {
            const int key = n == 88 ? 21 + j : 60 - n / 2 + (j * 7) % n;
            note(i * sectionTicks, sectionTicks - 48, key, 96);
        }
    }
    // Repeated sweeps across the whole keyboard. A note releases before
    // its next strike. The last two bars contain no new notes.
    for (int beat = 0; beat < 8; ++beat)
        for (int j = 0; j < 88; ++j)
            note(6 * sectionTicks + beat * ppq + j, beat == 7 ? ppq - j : 72,
                 21 + (37 * j) % 88, 84 + j % 24);
    seq.addEvent(MidiMessage::endOfTrack(), sections * sectionTicks);
    MidiFile midi;
    midi.setTicksPerQuarterNote(ppq);
    midi.addTrack(seq);
    MemoryOutputStream data;
    return midi.writeTo(data, 0) && file.replaceWithData(data.getData(), data.getDataSize());
}

static int create(Piano &p, auto &wait) {
    auto preset = fixture(".emberpreset"), midi = fixture(".mid");
    if (!p.hasInit() || preset.exists() || midi.exists()) {
        std::cerr << "Need White Grand M and an empty destination for the fixture." << std::endl;
        return 1;
    }
    EditState e;
    em_init_base(e.io.base);
    e.io.force = 127;
    auto panel = p.artistPanel();
    panel.masks[0] = panel.masks[1] = 127;
    panel.rotary = 2;
    std::fill_n(panel.levels, 7, 32);
    std::fill_n(panel.bars, 9, 8);
    for (int j = 0; j < 9; ++j)
        e.set(99 * 8 + 32 + j * 19, 4, 8);
    for (int base : {198 * 8, 210 * 8}) {
        e.set(base + 52, 2, 3); // Soft release and string resonance
        e.set(base + 57, 2, 3); // Piano unison
        e.set(base + 59, 2, 2); // Dynamics
    }
    const char *pads[] = {"S2064 - Evolving Pad 1 4.1.nsmp4", "S2065 - Super 12 Pad 4.1.nsmp4",
                          "S2068 - Sweet Saw Pad 2 4.1.nsmp4"};
    for (int j = 0; j < 3; ++j) {
        auto sample = p.library(2).getChildFile("Synth").getChildFile(pads[j]);
        if (!sample.existsAsFile()) {
            std::cerr << "Missing " << pads[j] << std::endl;
            return 1;
        }
        e.paths[j == 0 ? 2 : j + 4] = sample.getFullPathName();
        const int perf = (363 + 51 * j) * 8, v = (516 + 48 * j) * 8;
        e.set(perf, 1, 0);           // Sample
        e.set(perf + 64, 3, 1);      // Vibrato on
        e.set(perf + 298, 2, 3);     // Unison III
        e.set(v + 119, 2, 3);        // LFO to cutoff
        e.set(v + 125, 7, 42 + 7 * j);
        e.set(v + 156, 7, 15);
        e.set(v + 201, 7, 48);       // Retire the last pad voices within the two-bar tail
        e.set(v + 210, 3, 2);        // Ladder
        e.set(v + 213, 7, 91);
        e.set(v + 244, 7, 36);
        e.set(v + 277, 2, 3);        // Drive
        e.set(v + 279, 7, 32);
        e.set(v + 332, 1, 1);
    }
    // Six local chains, Organ A/B share one. No Global FX.
    for (int base : {130, 222, 277, 660, 715, 770}) {
        auto set = [&](int bit, int width, int value) { e.set(base * 8 + bit, width, value); };
        for (int bit : {0, 68, 135, 232, 223, 363})
            set(bit, 1, 1);
        set(64, 4, 6);    // Auto wah
        set(131, 4, 9);   // Ensemble variation
        set(405, 4, 2);   // Twin variation
        for (int bit : {136, 143, 150})
            set(bit, 7, 64);
        set(324, 1, 1);   // Analog delay, ping pong, bandpass
        set(325, 1, 1);
        set(326, 2, 3);
        set(359, 4, 10);  // Space
        set(397, 4, 11);  // Cathedral chorale
    }
    *p.knobs[0] = .18f;
    if (p.openArtist(p.whiteProgram(), &panel, e, "Ember Stress 01").failed() || !wait() ||
        p.savePreset(preset).failed() || !writeMidi(midi))
        return 1;
    return 0;
}

struct Transport : AudioPlayHead {
    int sample = 0;
    Optional<PositionInfo> getPosition() const override {
        PositionInfo pos;
        pos.setTimeInSamples(sample);
        pos.setTimeInSeconds(double(sample) / rate);
        pos.setBpm(120.);
        pos.setPpqPosition(2. * sample / rate);
        pos.setIsPlaying(true);
        return pos;
    }
};

// Repeat the exact two-bar chords without resetting DSP at the loop boundary.
// A held key can have multiple readers. Report both numbers before note-off.
static int loop(Piano &p, auto &wait, auto counts) {
    constexpr int block = 256;
    FileInputStream input(fixture(".mid"));
    MidiFile file;
    if (!file.readFrom(input, false) || file.getNumTracks() != 1 || file.getTimeFormat() != ppq)
        return 1;
    file.convertTimestampTicksToSeconds();
    const auto &seq = *file.getTrack(0);
    AudioBuffer<float> audio(2, block);
    MidiBuffer midi;
    midi.ensureSize(4096);
    Transport head;
    p.prepareToPlay(rate, block);
    p.setPlayHead(&head);
    const auto detach = ScopeGuard([&] { p.setPlayHead(nullptr); });
    bool ok = true;
    std::cout << "keys,pass,mean_pct,rms_db,PnoA,PnoB,SynA,SynB,SynC (held keys/voices)" << std::endl;
    for (int section : {4, 5}) {
        if (p.openPreset(fixture(".emberpreset")).failed() || !wait() || p.layers[0] != 127)
            return 1;
        const int first = section * frames;
        const int keys = section == 4 ? 32 : 88;
        double initial = 0;
        for (int pass = 1; pass <= 3; ++pass) {
            int event = 0, strikes = 0, releases = 0;
            double sum = 0, elapsed = 0;
            std::array<uint32, 5> held{};
            for (int pos = 0; pos < frames; pos += block) {
                head.sample = first + pos;
                midi.clear();
                while (event < seq.getNumEvents()) {
                    auto &msg = seq.getEventPointer(event)->message;
                    int offset = roundToInt(msg.getTimeStamp() * rate) - head.sample;
                    if (offset >= block)
                        break;
                    if (offset >= 0 && msg.isNoteOnOrOff()) {
                        midi.addEvent(msg, offset);
                        msg.isNoteOn() ? ++strikes : ++releases;
                    }
                    ++event;
                }
                audio.clear();
                auto start = std::chrono::steady_clock::now();
                p.processBlock(audio, midi);
                elapsed += std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
                if (pos == rate * 2)
                    for (size_t i = 0; i < held.size(); ++i)
                        held[i] = counts(i);
                if (pos >= rate && pos < rate * 3)
                    for (int c = 0; c < 2; ++c)
                        for (float x : std::span(audio.getReadPointer(c), block))
                            sum += double(x) * x;
            }
            if (pass == 1)
                initial = sum;
            std::cout << keys << "," << pass << "," << elapsed * 100 * rate / frames
                      << "," << 10 * std::log10(sum / (4 * rate));
            for (auto v : held)
                std::cout << "," << (v >> 16) << "/" << (v & 65535);
            std::cout << std::endl;
            ok &= strikes == keys && releases == keys && sum > 0 && std::isfinite(sum)
                  && std::abs(10 * std::log10(sum / initial)) < 1.0;
            for (auto v : held)
                ok &= int(v >> 16) == keys && int(v & 65535) == std::min(keys * 2, 96);
        }
    }
    return ok ? 0 : 1;
}

static int run(Piano &p, auto &wait, int block) {
    if (block <= 0 || block > 4096 || sections * frames % block != 0)
        return 1;
    auto result = p.openPreset(fixture(".emberpreset"));
    if (result.failed() || !wait() || p.layers[0] != 127 || p.layers[1] != 127) {
        std::cerr << "Check fixture and library: " << result.getErrorMessage() << std::endl;
        return 1;
    }
    FileInputStream input(fixture(".mid"));
    MidiFile file;
    if (!file.readFrom(input, false) || file.getNumTracks() != 1 || file.getTimeFormat() != ppq)
        return 1;
    file.convertTimestampTicksToSeconds();
    const auto &seq = *file.getTrack(0);
    if (std::abs(seq.getEndTime() - 32.) > 1.e-6)
        return 1;
    int event = 0, strikes = 0, releases = 0;
    MidiBuffer midi;
    midi.ensureSize(4096);
    AudioBuffer<float> audio(2, block);
    p.prepareToPlay(rate, block);
    p.mixerVisible = true;
    Transport head;
    p.setPlayHead(&head);
    const auto detach = ScopeGuard([&] { p.setPlayHead(nullptr); });
    std::cout << "48 kHz, frames per callback=" << block << std::endl;
    std::cout << "bars,mean_pct,p50_pct,p95_pct,p99_pct,overruns,blocks,peak,last_second_pct,hash" << std::endl;
    // Keep callback sizes and the MIDI timeline intact even when a block
    // straddles two sections. Attribute its cost to its starting section.
    int sample = -(frames / block) * block;
    for (int section = -1; section < sections; ++section) {
        std::vector<double> cost;
        cost.reserve(frames / block + 1);
        double total = 0, last = 0;
        int over = 0;
        uint64 hash = 14695981039346656037ULL;
        float peak = 0;
        int lastCount = 0;
        for (; sample < (section + 1) * frames; sample += block) {
            head.sample = sample;
            midi.clear();
            while (event < seq.getNumEvents()) {
                const auto &msg = seq.getEventPointer(event)->message;
                int offset = roundToInt(msg.getTimeStamp() * rate) - head.sample;
                if (offset >= block)
                    break;
                if (msg.isNoteOnOrOff()) {
                    if (head.sample + offset > 7 * frames || (msg.isNoteOn() && section == 7))
                        return 1;
                    midi.addEvent(msg, offset);
                    msg.isNoteOn() ? ++strikes : ++releases;
                }
                ++event;
            }
            audio.clear();
            using Clock = std::chrono::steady_clock;
            auto start = Clock::now();
            p.processBlock(audio, midi);
            double pct = std::chrono::duration<double>(Clock::now() - start).count() * rate * 100 / block;
            total += pct;
            if (sample >= (section + 1) * frames - rate) {
                last += pct;
                ++lastCount;
            }
            over += pct > 100.;
            cost.push_back(pct);
            for (int c = 0; c < 2; ++c)
                for (float x : std::span(audio.getReadPointer(c), block)) {
                    hash = (hash ^ std::bit_cast<uint32>(x)) * 1099511628211ULL;
                    if (!std::isfinite(x))
                        return 1;
                    peak = jmax(peak, std::abs(x));
                }
        }
        std::sort(cost.begin(), cost.end());
        if (section < 0)
            std::cout << "idle";
        else
            std::cout << 1 + 2 * section << "-" << 2 + 2 * section;
        std::cout << "," << total / cost.size();
        for (int q : {50, 95, 99})
            std::cout << "," << cost[cost.size() * q / 100];
        std::cout << "," << over << "," << cost.size() << "," << peak << "," << last / lastCount
                  << "," << std::hex << hash << std::dec << std::endl;
        if (peak >= 1 || (section < 0 && peak != 0) || (section >= 0 && section < 7 && peak < 1.e-6f))
            return 1;
    }
    for (auto &v : p.layerPeak)
        if (v.load() <= 0)
            return 1;
    std::cout << "note-ons=" << strikes << " note-offs=" << releases << " active layers=7" << std::endl;
    return strikes == 853 && releases == strikes ? 0 : 1;
}
} // namespace stress
