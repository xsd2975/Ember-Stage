// Independent DAW tracks share a transport and a deadline, never a processor.
#include <barrier>
namespace play {
constexpr int block = 256;
using stress::rate;
using stress::frames;
struct Track {
    std::unique_ptr<Piano> owned;
    Piano &p;
    AudioBuffer<float> audio{2, block};
    MidiBuffer midi;
    explicit Track(Piano *first)
        : owned(first ? nullptr : std::make_unique<Piano>()), p(first ? *first : *owned) {
        midi.ensureSize(4096);
        p.prepareToPlay(rate, block);
    }
    ~Track() { p.setPlayHead(nullptr); }
    void render() { p.processBlock(audio, midi); }
};

static int run(Piano &first, auto &waitFor, String program, int count) {
    if (count < 1 || count > 8 || !first.hasInit())
        return 1;
    auto dir = File::getCurrentWorkingDirectory();
    FileInputStream input(dir.getChildFile("Ember Play 01.mid"));
    MidiFile file;
    if (!file.readFrom(input, false) || file.getNumTracks() != 1 || file.getTimeFormat() != stress::ppq)
        return 1;
    file.convertTimestampTicksToSeconds();
    const auto &seq = *file.getTrack(0);
    if (std::abs(seq.getEndTime() - 16.) > 1.e-6)
        return 1;
    stress::Transport head;
    std::vector<std::unique_ptr<Track>> tracks;
    for (int i = 0; i < count; ++i) {
        auto &t = *tracks.emplace_back(std::make_unique<Track>(i == 0 ? &first : nullptr));
        if (!waitFor(t.p))
            return 1;
        if (program != "white") {
            auto preset = program == "stress" ? dir.getChildFile("../Stress/Ember Stress 01.emberpreset")
                                              : t.p.artistFolder().getChildFile(program);
            if (t.p.openPreset(preset).failed() || !waitFor(t.p) ||
                t.p.currentPreset() != preset.getFileNameWithoutExtension()) {
                std::cerr << "Could not load " << preset.getFullPathName() << std::endl;
                return 1;
            }
        }
        t.p.scene = 0;
        t.p.mixerVisible = true;
        t.p.setPlayHead(&head);
        if (!t.p.layers[0] || t.p.layers[0] != first.layers[0])
            return 1;
    }

    // Start extra host threads once. The two barriers include dispatch and
    // the wait for the slowest track, but exclude feeding MIDI and checking PCM.
    std::barrier sync(count);
    bool done = false;
    std::vector<std::thread> hosts;
    for (int i = 1; i < count; ++i) {
        hosts.emplace_back([&, i] {
            for (;;) {
                sync.arrive_and_wait();
                if (done)
                    break;
                tracks[i]->render();
                sync.arrive_and_wait();
            }
        });
    }
    const auto stop = ScopeGuard([&] {
        done = true;
        sync.arrive_and_wait();
        for (auto &host : hosts)
            host.join();
    });
    int event = 0, notes = 0, offs = 0, pedals = 0;
    std::cout << "section,tracks,mask,p50,p95,p99,overruns,blocks,peak,hash" << std::endl;
    int sample = -frames / 2;
    for (int section = -1; section < 4; ++section) {
        std::vector<double> times;
        times.reserve(frames / block);
        int over = 0;
        float peak = 0;
        uint64 hash = 14695981039346656037ULL;
        for (; sample < (section + 1) * frames; sample += block) {
            head.sample = sample;
            for (auto &t : tracks) {
                t->audio.clear();
                t->midi.clear();
            }
            while (event < seq.getNumEvents()) {
                const auto &msg = seq.getEventPointer(event)->message;
                int offset = roundToInt(msg.getTimeStamp() * rate) - sample;
                if (offset >= block)
                    break;
                if (msg.isNoteOnOrOff() || msg.isControllerOfType(64)) {
                    notes += msg.isNoteOn();
                    offs += msg.isNoteOff();
                    pedals += msg.isControllerOfType(64);
                    for (auto &t : tracks)
                        t->midi.addEvent(msg, offset);
                }
                ++event;
            }
            using Clock = std::chrono::steady_clock;
            auto start = Clock::now();
            if (count > 1)
                sync.arrive_and_wait();
            tracks.front()->render();
            if (count > 1)
                sync.arrive_and_wait();
            double pct = std::chrono::duration<double>(Clock::now() - start).count() * rate * 100 / block;
            times.push_back(pct);
            over += pct > 100.;
            for (int c = 0; c < 2; ++c) {
                const float *data = tracks.front()->audio.getReadPointer(c);
                for (int i = 1; i < count; ++i)
                    if (std::memcmp(data, tracks[i]->audio.getReadPointer(c), block * sizeof(float))) {
                        std::cerr << "Track mismatch at frame " << sample << std::endl;
                        return 1;
                    }
                for (float x : std::span(data, block)) {
                    if (!std::isfinite(x))
                        return 1;
                    peak = jmax(peak, std::abs(x));
                    hash = (hash ^ std::bit_cast<uint32>(x)) * 1099511628211ULL;
                }
            }
        }
        std::sort(times.begin(), times.end());
        constexpr const char *names[] = {"idle", "single", "chords", "pedal", "tail"};
        std::cout << names[section + 1] << "," << count << "," << first.layers[0].load();
        for (int q : {50, 95, 99})
            std::cout << "," << times[times.size() * q / 100];
        std::cout << "," << over << "," << times.size() << "," << peak << ","
                  << std::hex << hash << std::dec << std::endl;
        if (section >= 0 && section < 3 && peak < 1.e-6f)
            return 1;
    }
    return notes == 56 && offs == notes && pedals == 4 ? 0 : 1;
}
} // namespace play
