#include <juce_audio_utils/juce_audio_utils.h>
#include "BinaryData.h"
#include <bit>
#include <set>
#include <deque>
#include <optional>
#include <thread>
#include <condition_variable>
#include <mutex>
using namespace juce;
#include "program_render.h"
extern "C" {
struct Artist;
struct ArtistCache;
struct ProgramPanel {
    uint8 masks[2]{}, scene{}, levels[7]{}, bars[9]{}, rotary{}, drive{}, split[3]{}, kinds[7]{};
};
static_assert(sizeof(ProgramPanel) == 31);
struct EditIo {
    uint32 version{};
    uint8 force{}, zones[7]{}, base[824]{}, delta[824]{};
    char names[7][512]{};
    struct PianoInfo {
        uint16 version;
        uint8 kind, flags;
    } pianos[2]{};
};
static_assert(sizeof(EditIo) == 5252);
void em_sound_name(uint32, bool, char *, size_t);
bool em_import_ext(const char *);
void em_import_patterns(char *, size_t);
uint64_t em_link_read(const char *, uint8 *, size_t);
bool em_import(uint8, const char *, const char *, bool (*)(void *, int), void *, char *, size_t);
void em_init_base(uint8 *base);
uint8 em_section(const uint8 *, size_t, uint8, uint8 *, uint32 *);
uint32 em_library_id(const char *);
Artist *em_prepare_edit(const char *, ArtistCache *, ProgramPanel *, EditIo *, const char *const *, uint8, uint8 *);
uint8 em_organ_options(const Artist *);
void em_inherit_edit(Artist *, Artist *, uint8);
void em_follow_controls(Artist *, Artist *, uint8, uint8, uint8);
void em_retire(Artist *);
ArtistCache *em_cache();
void em_map_cache(ArtistCache *, const char *);
void em_drop_cache(ArtistCache *);
void em_drop_program(Artist *);
void em_sound(Artist *, const int8_t *);
void em_organ_sound(Artist *, uint8_t, uint8_t);
void em_program_event(Artist *, uint8, uint8, uint8);
void em_local_event(Artist *, uint8, uint8, uint8);
void em_midi_route(Artist *, uint8, uint8, uint8, uint8, const uint8 *, uint8);
void em_transport(Artist *, double, uint8, int);
void em_tail_transport(Artist *, double, uint8, float);
void em_tap_bpm(Artist *, int);
uint32 em_clock_info(const Artist *);
uint32 em_synth_motion(const Artist *, uint32);
uint32 em_vibrato_motion(const Artist *, uint32);
void em_program_config(Artist *, const ProgramPanel *, double, const float *, float);
void em_mix_outputs(Artist *, float *const *, size_t, float, float, const uint8 *, uint8, const RenderDispatch *);
void em_layer_peaks(Artist *, float *);
}
static bool indexedFile(const File &f) {
    auto n = f.getParentDirectory().getFileName();
    return n.startsWith("@=L-") || n.startsWith("@=M-");
}
static int64 librarySize(const File &f) {
    return indexedFile(f) ? (int64)em_link_read(f.getFullPathName().toRawUTF8(), nullptr, 0) : f.getSize();
}
static const char *names[] = {"Volume", "Touch", "Release", "Timbre", "Space", "Key Up"};
static const char *ids[] = {"volume", "touch", "release", "timbre", "space", "keyUp"};
static constexpr float defaults[] = {.68f, .50f, .4f, .5f, .16f, .22f};

#include "midi_extern_state.h"
#include "program_outputs.h"
#include "program_library.h"
struct EditState {
    OutputRoutes outputs = defaultRoutes;
    ExternSettings ext;
    bool auxEnabled = false;
    uint8 auxMask = 0, auxCurve = 1;
    EditIo io{};
    // The DSP consumes the expanded global settings in io. Retain the
    // displaced layer values separately for undo, Live and host recall.
    struct LocalFx {
        uint8 source{}; // bus + 1, zero for imports without a local snapshot
        uint8 values[6][14]{}; // longest effect is Delay (40 + 70 bits)
    } localFx[3]{};
    // Only an unresolved import uses bit 7. The loader publishes the resolved
    // Poly A/B, Close Mic and three rotary speed Morph flags to the editor.
    static constexpr uint8 readProgramOrgan = 0x80;
    uint8 organOptions = readProgramOrgan;
    bool pedalTap{}, scenePedal{};
    String paths[7];
    void set(int bit, int width, int value) {
        jassert(bit >= 0 && width > 0 && width <= 30 && bit + width <= 824 * 8);
        for (int i = bit; i < bit + width; ++i) {
            int mask = 1 << (7 - i % 8);
            int v = ((unsigned)value >> (width - 1 - i + bit)) & 1;
            auto &d = io.delta[i / 8];
            d = (uint8)((d & ~mask) | ((io.base[i / 8] ^ (v ? mask : 0)) & mask));
        }
    }
    void save(XmlElement &xml, const SoundLibrary &library) const {
        ext.save(xml);
        for (int i = 0; i < 7; ++i)
            xml.setAttribute("partBus" + String(i), (int)outputs[i]);
        xml.setAttribute("auxEnabled", auxEnabled);
        xml.setAttribute("auxMask", (int)auxMask);
        xml.setAttribute("auxCurve", (int)auxCurve);
        xml.setAttribute("editVersion", (int)io.version);
        if (organOptions != readProgramOrgan)
            xml.setAttribute("organOptions", (int)organOptions);
        xml.setAttribute("pedalTap", pedalTap);
        xml.setAttribute("scenePedal", scenePedal);
        xml.setAttribute("editMask", (int)io.force);
        xml.setAttribute("editDelta", String::toHexString(io.delta, 824, 0));
        for (int i = 0; i < 3; ++i)
            if (localFx[i].source)
                xml.setAttribute("localFx" + String(i), String::toHexString(&localFx[i], sizeof(LocalFx), 0));
        for (int i = 0; i < 7; i++)
            if (paths[i].isNotEmpty())
                xml.setAttribute("sound" + String(i), library.store(paths[i]));
    }
    bool restore(const XmlElement &xml, const SoundLibrary &library) {
        // A pre-Poly Ember project has an edit version but no option flags.
        // Such sessions keep Single even if the source has Poly enabled.
        organOptions = xml.hasAttribute("organOptions") || xml.hasAttribute("editVersion")
                           ? (uint8)(xml.getIntAttribute("organOptions") & 63)
                           : readProgramOrgan;
        if (!xml.hasAttribute("editDelta"))
            return true;
        MemoryBlock data;
        data.loadFromHexString(xml.getStringAttribute("editDelta"));
        if (data.getSize() != 824)
            return false;
        std::memcpy(io.delta, data.getData(), 824);
        for (int i = 0; i < 3; ++i) {
            auto &fx = localFx[i];
            fx = {};
            MemoryBlock saved;
            saved.loadFromHexString(xml.getStringAttribute("localFx" + String(i)));
            if (saved.getSize() == sizeof(LocalFx) && saved[0] >= 1 && saved[0] <= 6)
                std::memcpy(&fx, saved.getData(), sizeof(LocalFx));
        }
        io.version = (uint32)xml.getIntAttribute("editVersion");
        ext.restore(xml);
        for (int i = 0; i < 7; ++i)
            outputs[i] = (uint8)OutputSettings::validate(i, xml.getIntAttribute("partBus" + String(i), -1), true);
        auxEnabled = xml.getBoolAttribute("auxEnabled");
        auxMask = (uint8)(xml.getIntAttribute("auxMask") & 127);
        auxCurve = (uint8)jlimit(0, 2, xml.getIntAttribute("auxCurve", 1));
        pedalTap = xml.getBoolAttribute("pedalTap");
        scenePedal = xml.getBoolAttribute("scenePedal");
        io.force = (uint8)(xml.getIntAttribute("editMask") & 127);
        for (int i = 0; i < 7; i++) {
            paths[i] = library.resolve(xml.getStringAttribute("sound" + String(i)));
            if (paths[i].isNotEmpty() &&
                (!File::isAbsolutePath(paths[i]) ||
                 !File(paths[i]).hasFileExtension(i < 2 ? "npno" : "nsmp;nsmp3;nsmp4") || !File(paths[i]).existsAsFile()))
                return false;
        }
        return true;
    }
};
class Piano final : public AudioProcessor {
#ifdef EMBER_PANEL_TEST
    friend int main(int, char **);
#endif
    mutable CriticalSection libraryLock;
    SoundLibrary locations = SoundLibrary::discover();
    // Only the loader owns this cache. A different library may have another
    // firmware image and SSD mirror, even if its program names are identical.
    File cacheRoot, cacheMirror;
    ArtistCache *cacheFor(const String &program) {
        // Match the bank layout used by assets() and the OS lookup in Rust.
        auto root = File(program).getParentDirectory().getParentDirectory().getParentDirectory();
        auto lib = libraryPaths();
        auto mirror = lib.root == root ? lib.mirror : File{};
        if (root != cacheRoot || mirror != cacheMirror) {
            if (cacheRoot != File{}) {
                auto *freshCache = em_cache();
                em_drop_cache(cache);
                cache = freshCache;
            }
            if (mirror != File{})
                em_map_cache(cache, mirror.getFullPathName().toRawUTF8());
            cacheRoot = root;
            cacheMirror = mirror;
        }
        return cache;
    }
    uint16 playing[128]{};
    double rate = 44100;
    // Audio-thread timestamps, including MIDI offsets within a host block.
    struct TapCounter {
        int64 frames{}, first{}, last{};
        int count{};
        bool down{};
    } tap;
    void tapEvent(int offset, bool down, bool direct = false) {
        bool rising = down && !tap.down;
        tap.down = down;
        if (!rising || (!direct && !tapEnabled))
            return;
        auto now = tap.frames + offset;
        if (!tap.count || now - tap.last < rate * .25 || now - tap.last > rate * 2.) {
            tap.first = now;
            tap.count = 0;
        }
        tap.last = now;
        if (++tap.count >= 4) {
            int bpm = jlimit(30, 240, roundToInt(60. * rate * (tap.count - 1) / (now - tap.first)));
            pedalBpm = bpm;
            em_tap_bpm(artist, bpm);
        }
    }
    std::mutex mutex;
    std::condition_variable ready;
    bool quit = false;
    std::thread loader;
    ArtistCache *cache = em_cache();
    Artist *artist = nullptr;
    RenderPool renderPool;
    ProgramPanel panel{}, restorePanel{};
    String programPath, programRequest, programStatus;
    String userSource, requestedSource;
    bool queuedProgram = false, restoreProgram = false;
    int requestedCombo = -1, requestedPart = -1;
    unsigned programTicket = 0, completedTicket = 0;
    bool queuedEdit = false;
    EditState desired{}, applied{};
    String restoreTitle;
    ProgramPanel capture(ProgramPanel x) {
        x.scene = (uint8)scene.load();
        for (int i = 0; i < 2; ++i)
            x.masks[i] = (uint8)layers[i].load();
        for (int i = 0; i < 7; ++i) {
            int val = level(i).load();
            if ((100 * x.levels[i] + 63) / 127 != val)
                x.levels[i] = (uint8)((val * 127 + 50) / 100);
        }
        for (int i = 0; i < 9; ++i)
            x.bars[i] = (uint8)bars[i].load();
        x.rotary = (uint8)rotary.load();
        x.drive = (uint8)drive.load();
        return x;
    }
    void applyPanel(const ProgramPanel &x) {
        scene = x.scene;
        for (int i = 0; i < 2; ++i)
            layers[i] = x.masks[i];
        for (int i = 0; i < 7; ++i)
            level(i) = (100 * x.levels[i] + 63) / 127;
        for (int i = 0; i < 9; ++i)
            bars[i] = x.bars[i];
        rotary = x.rotary;
        drive = x.drive;
    }
  public:
    enum class Preview { off, loading, ready, failed };
    std::atomic<Preview> previewState{Preview::off};

  private:
    struct PreviewRequest {
        String path;
        EditState edit;
        ProgramPanel panel;
        bool saved = false;
        float params[6]{};
    } previewRequest;
    bool queuedPreview = false;
    unsigned previewTicket = 0;
    void cancelPreviewLocked() {
        ++previewTicket;
        queuedPreview = false;
        previewState = Preview::off;
    }
#include "program_tails.h"
    bool requestReset = false;
    void work() {
        bool watching = false;
        std::unique_lock lock(mutex);
        for (;;) {
            auto workPending = [this] { return queuedProgram || queuedEdit || queuedPreview || quit || hasMidiJobs(); };
            while (!workPending()) {
                if (!watching)
                    ready.wait_for(lock, std::chrono::milliseconds(30), workPending);
                else {
                    ready.wait_for(lock, std::chrono::milliseconds(30), workPending);
                    if (tailsFinished.load()) {
                        lock.unlock();
                        watching = reclaimTails();
                        lock.lock();
                    }
                }
            }
            if (quit)
                return;
            if (hasMidiJobs()) {
                drainMidi(lock);
                if (quit)
                    return;
                if (!queuedProgram && !queuedEdit && !queuedPreview)
                    continue;
            }
            // The cache has one owner. Auditions use the same background
            // loader but never replace the user's editor, Live or host state.
            if (queuedPreview && !queuedProgram && !queuedEdit) {
                auto request = previewRequest;
                const auto version = previewTicket;
                queuedPreview = false;
                lock.unlock();
                if (tailsFinished.load())
                    watching = reclaimTails();
                ProgramPanel target{};
                const char *paths[7];
                for (int i = 0; i < 7; ++i)
                    paths[i] = request.edit.paths[i].toRawUTF8();
                uint8 lowMemory{};
                auto *voice = em_prepare_edit(request.path.toRawUTF8(), cacheFor(request.path), &target, &request.edit.io,
                                              paths, request.edit.organOptions, &lowMemory);
                {
                    const ScopedLock audio(getCallbackLock());
                    std::lock_guard state(mutex);
                    if (!quit && version == previewTicket) {
                        releaseAudition();
                        if (voice) {
                            em_follow_controls(voice, artist, sustainValue, sostenutoValue, softValue);
                            audition = &reserveTail(voice);
                            audition->outputs = output.resolve(request.edit.outputs);
                            auditionPanel = request.saved ? request.panel : target;
                            std::copy_n(request.params, 6, auditionParams);
                            audition->space = auditionParams[4];
                            watching = true;
                        }
                        previewState = audition ? Preview::ready : Preview::failed;
                    }
                }
                em_drop_program(voice);
                lock.lock();
                continue;
            }
            bool editing = queuedEdit;
            auto job = desired;
            auto parts = std::exchange(partRequests, PartRequests{});
            auto id = programTicket;
            auto path = editing ? programPath : programRequest;
            auto restore = restoreProgram;
            auto hardReset = requestReset;
            auto saved = restorePanel;
            queuedProgram = queuedEdit = false;
            lock.unlock();
            if (tailsFinished.load())
                watching = reclaimTails();
            prepareParts(parts, job, File(path));
            ProgramPanel x{};
            const char *paths[7];
            for (int i = 0; i < 7; i++)
                paths[i] = job.paths[i].toRawUTF8();
            uint8 lowMemory{};
            auto *fresh = em_prepare_edit(path.toRawUTF8(), cacheFor(path), &x, &job.io, paths, job.organOptions,
                                          &lowMemory);
            if (fresh)
                job.organOptions = em_organ_options(fresh);
            {
                const ScopedLock audio(getCallbackLock());
                std::lock_guard state(mutex);
                if (!quit && id == programTicket) {
                    completedTicket = id;
                    programRequest.clear();
                    programStatus.clear();
                    if (fresh && (!editing || tapEnabled != job.pedalTap)) {
                        tapEnabled = job.pedalTap;
                        tap = {};
                    }
                    if (fresh && editing) {
                        uint8 changed = 0;
                        for (int i = 0; i < 7; i++)
                            if (applied.paths[i] != job.paths[i])
                                changed |= 1 << i;
                        em_inherit_edit(fresh, artist, changed);
                        std::swap(artist, fresh);
                        std::copy_n(x.kinds, 7, panel.kinds);
                        std::copy_n(x.split, 3, panel.split);
                        applied = desired = job;
                        finishParts(parts);
                        ++revision;
                    } else if (fresh) {
                        applied = desired = job;
                        pedalBpm = 0;
                        clockInfo = 0;
                        solo = -1;
                        std::swap(artist, fresh);
                        if (hardReset || !fresh)
                            reset();
                        else
                            transition(fresh);
                        watching = tailsFinished || tails[0].active || tails[1].active;
                        if (restore) {
                            std::copy_n(x.kinds, 7, saved.kinds);
                            std::copy_n(x.split, 3, saved.split);
                            x = saved;
                        }
                        liveSlot = requestedLive;
                        bankHint = requestedBank;
                        applyPanel(x);
                        replayAutomation();
                        initSource = isInit(File(path));
                        initMidiPanel(x);
                        bypassFast = ((job.io.base[515 / 8] ^ job.io.delta[515 / 8]) & (128 >> (515 % 8))) != 0;
                        panel = x;
                        programPath = path;
                        userSource = requestedSource;
                        presetTitle =
                            restoreTitle.isEmpty() ? File(path).getFileNameWithoutExtension() : restoreTitle;
                        presetIndex = requestedCombo;
                        if (requestedPart >= 0 && (pcExtMode.load() & 1))
                            pendingPartAddress = requestedPart;
                        ++revision;
                        ++generation;
                    } else {
                        desired = applied;
                        ++revision;
                        if ((!artist || !File(programPath).isAChildOf(artistFolder())) &&
                            (restore || path != tineProgram().getFullPathName())) {
                            // A missing/corrupt startup bank must not leave an empty editor.
                            programRequest = tineProgram().getFullPathName();
                            queuedProgram = true;
                            requestedLive = requestedBank = -1;
                            restoreProgram = false;
                            requestedCombo = requestedPart = -1;
                            requestedSource.clear();
                            restoreTitle.clear();
                            ++programTicket;
                        }
                        if (lowMemory)
                            programStatus = editing ? "Edit failed / low memory" : "Load failed / low memory";
                        else
                            programStatus = editing ? "Edit failed / check sound" : "Load failed / check Program";
                    }
                }
            }
            em_drop_program(fresh);
            lock.lock();
        }
    }
    void clearLights() {
        std::fill_n(playing, 128, 0);
        for (auto &k : lights)
            k = false;
        pedal = false;
        velocity = 0;
    }

  public:
    static constexpr int points[] = {0, 36, 41, 48, 53, 60, 65, 72, 77, 84, 89, 96};
    std::atomic<int> morph[3]{};
    // A piano or synth can use the cabinet while the Organ send is off.
    std::atomic<bool> bypassFast{false};
    bool busy() {
        std::lock_guard l(mutex);
        return programTicket != completedTicket || hasMidiJobs();
    }
    bool programReady() {
        std::lock_guard l(mutex);
        return artist && programRequest.isEmpty();
    }
    SoundLibrary libraryPaths() const {
        const ScopedLock guard(libraryLock);
        return locations;
    }
    File artistFolder() const {
        // Give synthetic programs a stable relative identity even without a library.
        auto root = libraryPaths().root;
        if (root == File{})
            root = SoundLibrary::module();
        return root.getChildFile("Artist Programs");
    }
    File whiteProgram() const { return artistFolder().getChildFile("Ember/White Grand M.init"); }
    File tineProgram() const { return artistFolder().getChildFile("Ember/Init Tine.init"); }
    File whiteBank() const {
        auto libraryRoot = libraryPaths().root;
        return libraryRoot == File{}
                   ? File{}
                   : libraryRoot.getChildFile(SoundLibrary::white);
    }
    bool hasInit() const { return whiteBank().existsAsFile(); }
    File initProgram() const { return hasInit() ? whiteProgram() : tineProgram(); }
    bool isInit(const File &file) const { return file == whiteProgram() || file == tineProgram(); }
    String artistPath() {
        std::lock_guard l(mutex);
        return programRequest.isNotEmpty() ? programRequest : programPath;
    }
    ProgramPanel artistPanel() {
        std::lock_guard l(mutex);
        return panel;
    }
    std::atomic<int> stick{-1}, solo{-1}, scroll{0}, generation{1}, revision{1};
    bool readEdit(EditState &dest, int &rev, int &gen) {
        std::lock_guard state(mutex);
        if (!artist || programRequest.isNotEmpty())
            return false;
        rev = revision;
        gen = generation;
        dest = desired;
        return true;
    }
    bool sendEdit(const EditState &next, int gen) {
        std::lock_guard state(mutex);
        if (!artist || gen != generation || programRequest.isNotEmpty())
            return false;
        publishEdit(desired, next);
        desired = next;
        ++programTicket;
        queuedEdit = true;
        ready.notify_one();
        return true;
    }
    // When no library exists, bind the writable import location without resetting Init edits.
    Result bindImportRoot(const File &root) {
        auto next = SoundLibrary::at(root);
        auto result = next.persist();
        if (result.failed()) return result;
        std::lock_guard state(mutex);
        auto old = artistFolder();
        const ScopedLock guard(libraryLock);
        locations = next;
        auto rebase = [&](String &path) {
            if (path.isNotEmpty() && File(path).isAChildOf(old))
                path = root.getChildFile("Artist Programs").getChildFile(File(path).getRelativePathFrom(old)).getFullPathName();
        };
        rebase(programPath);
        rebase(programRequest);
        for (auto &s : live.slots) rebase(s.path);
        rebase(live.previous.path);
        return Result::ok();
    }
    Result chooseLibrary(const File &folder) {
        auto next = libraryPaths();
        if (next.root != folder)
            next = SoundLibrary::at(folder);
        auto status = next.persist();
        if (status.failed() || libraryPaths().root == folder)
            return status;
        auto init = folder.getChildFile("Artist Programs/Ember").getChildFile(
            folder.getChildFile(SoundLibrary::white).existsAsFile() ? "White Grand M.init" : "Init Tine.init");
        return queueArtist(init, &next);
    }
    Result openArtist(const File &file, const ProgramPanel *saved = nullptr, const EditState &edit = {},
                      String title = {}, int combo = -1, bool hardReset = false, int targetLive = -1,
                      int targetBank = -1, int part = -1, String source = {}) {
        if (file == File{} || (!isInit(file) && (!file.hasFileExtension("ns4p") || (!indexedFile(file) && file.getSize() != 868) ||
                                                 !file.isAChildOf(artistFolder()) ||
                                                 !file.getSiblingFile("instruments.tsv").existsAsFile())))
            return Result::fail("Choose a Stage 4 program from Artist Programs with its instrument index.");
        return queueArtist(file, nullptr, saved, edit, title, combo, hardReset, targetLive, targetBank, part, source);
    }
private:
    Result queueArtist(const File &file, const SoundLibrary *next, const ProgramPanel *saved = nullptr,
                       const EditState &edit = {}, String title = {}, int combo = -1, bool hardReset = false,
                       int targetLive = -1, int targetBank = -1, int part = -1, String source = {}) {
        {
            std::lock_guard l(mutex);
            cancelPreviewLocked();
            pendingAddress = pendingPartAddress = -1;
            requestedPart = part;
            partRequests = {};
            prepareLiveLocked(hardReset, targetLive);
            if (next) {
                auto old = artistFolder();
                const ScopedLock guard(libraryLock);
                locations = *next;
                auto folder = locations.root.getChildFile("Artist Programs");
                auto rebase = [&](ProgramSnapshot &s) {
                    if (s.path.isNotEmpty() && File(s.path).isAChildOf(old))
                        s.path = folder.getChildFile(File(s.path).getRelativePathFrom(old)).getFullPathName();
                };
                for (auto &s : live.slots)
                    rebase(s);
                rebase(live.previous);
            }
            requestedBank = !hardReset && targetLive >= 0 ? bankHint.load() : targetBank;
            requestReset = hardReset;
            requestedCombo = combo;
            requestedSource = source;
            ++programTicket;
            queuedProgram = true;
            queuedEdit = false;
            desired = edit;
            restoreTitle = title;
            snapshotAutomation();
            programRequest = file.getFullPathName();
            programStatus = "Loading / " + file.getFileNameWithoutExtension();
            restoreProgram = saved != nullptr;
            if (saved)
                restorePanel = *saved;
        }
        ready.notify_one();
        return Result::ok();
    }
public:
    // Old projects used view 2 for a retired editor. Keep its Stage 88 fallback.
    static constexpr int settingsView = 3, studioView = 4;
    std::atomic<float> studioPeak[2]{};
    std::atomic<float> layerPeak[7]{};
    std::atomic<bool> mixerVisible{false};
    std::atomic<uint32> synthMotion[3]{};
    std::atomic<uint32> vibratoMotion[3]{};
    std::atomic<int> view{0};
    File library(int slot) const {
        auto libraryRoot = libraryPaths().root;
        return libraryRoot == File{}
                   ? File{}
                   : libraryRoot.getChildFile(slot == 2 ? "Sample Library 4" : "Piano Library");
    }
    std::atomic<int> scene{0}, layers[2]{{1}, {1}}, rotary{1}, drive{20};
    std::atomic<int> levels[7]{};
    std::atomic<int> bars[9]{{8}, {8}, {8}, {0}, {0}, {0}, {0}, {0}, {0}};
    std::atomic<int> &level(int i) { return levels[i]; }
    std::atomic<bool> lights[128]{}, pedal{false}, panic{false};
    std::atomic<uint32> clockInfo{0};
    std::atomic<bool> tapEnabled{false};
    std::atomic<int> pedalBpm{0};
    std::atomic<int> velocity{0};
    MidiKeyboardState keyboard;
    AudioParameterFloat *knobs[6]{};
#include "program_automation.h"
    OutputSettings output;
    OutputStage outputStage;
    // The standalone player negotiates one main output bus against the
    // number of active device channels. Its selector uses the default size.
    static BusesProperties ioLayout(bool standalone) {
        if (standalone)
            return BusesProperties().withInput("Unused", AudioChannelSet::mono(), false)
                                    .withOutput("Out", AudioChannelSet::quadraphonic(), true);
        return BusesProperties().withOutput("Out", AudioChannelSet::stereo(), true)
                                .withOutput("Out 3-4", AudioChannelSet::stereo(), false);
    }
    explicit Piano(bool standalone = JUCEApplicationBase::isStandaloneApp()) : AudioProcessor(ioLayout(standalone)) {
        resetSound();
        output.loadDefaults();
        if (standalone)
            getBus(false, 0)->setCurrentLayout(AudioChannelSet::stereo());
        openArtist(initProgram());
        for (int i = 0; i < 6; i++) {
            knobs[i] = new AudioParameterFloat(ParameterID(ids[i], 1), names[i],
                                               NormalisableRange<float>(0.f, 1.f), defaults[i]);
            addParameter(knobs[i]);
        }
        initAutomation();
        loader = std::thread([this] { work(); });
    }
    ~Piano() override {
        {
            std::lock_guard l(mutex);
            quit = true;
        }
        ready.notify_one();
        loader.join();
        for (auto &t : tails)
            em_drop_program(t.voice);
        em_drop_program(artist);
        em_drop_cache(cache);
    }
    const String getName() const override { return "Ember Stage"; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return true; }
    bool isMidiEffect() const override { return false; }
    double getTailLengthSeconds() const override { return 8.; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram(int) override {}
    const String getProgramName(int) override { return {}; }
    void changeProgramName(int, const String &) override {}
    bool hasEditor() const override { return true; }
    AudioProcessorEditor *createEditor() override;
    String presetTitle;
    std::atomic<int> presetIndex{-1};
    std::atomic<bool> octaveLabels{false};
    // Append to the saved acoustic indices. Missing fields in older sessions
    // read as zero, retaining their original Clean / Normal sound.
    static constexpr int tonewheelMode = 9, clickLevel = 10;
    // Host state and DSP use absolute dB. Only the display is relative to
    // the new reference, so old projects keep their exact pedal balance.
    static constexpr int pedalLevel = 1, pedalReferenceDb = 18;
    static constexpr int soundRange[] = {6, pedalReferenceDb + 18, 2, 1, 1, 1, 1, 1, 2, 2, 1};
    static int clampSound(int i, int value) {
        return jlimit(i == pedalLevel ? -6 : i >= 7 ? 0 : -soundRange[i], soundRange[i], value);
    }
    static constexpr int soundCount = (int)std::size(soundRange);
    std::atomic<int> sound[soundCount]{};
    void resetSound() {
        for (int i = 0; i < soundCount; ++i)
            sound[i] = i == pedalLevel ? pedalReferenceDb : i == tonewheelMode ? 1 : 0;
    }
    void saveSound(XmlElement &xml) const {
        for (int i = 0; i < soundCount; ++i)
            xml.setAttribute("acoustic" + String(i), sound[i].load());
    }
    static constexpr const char *combinations[] = {"Piano A",  "Dual Piano", "Piano + Sample",
                                                   "B3 Organ", "C4 Trio",    "Sample Solo"};
    static constexpr int comboCount = std::size(combinations);
    String userPreset() {
        std::lock_guard l(mutex);
        return userSource;
    }
    String currentPreset() {
        std::lock_guard l(mutex);
        return programStatus.isNotEmpty() ? programStatus : presetTitle;
    }
#include "program_state.h"
#include "program_live.h"
#include "program_banks.h"
#include "midi_controls.h"
#include "program_parts.h"
#include "midi_routing.h"
#include "midi_extern.h"
#include "midi_output.h"
#include "midi_pedals.h"
#include "midi_learn.h"
    Result savePreset(const File &dest) {
        if (!dest.hasFileExtension("emberpreset"))
            return Result::fail("Use the .emberpreset extension.");
        XmlElement program("Ember");
        {
            std::lock_guard l(mutex);
            if (programTicket != completedTicket || !artist)
                return Result::fail("Wait for the Program to finish loading.");
            writeProgramLocked(program);
        }
        program.setAttribute("version", 1);
        program.setAttribute("preset", dest.getFileNameWithoutExtension());
        program.setAttribute("presetIndex", -1);
        if (!program.writeTo(dest))
            return Result::fail("Could not write the preset.");
        std::lock_guard l(mutex);
        userSource = dest.getFullPathName();
        bankHint = -1;
        presetTitle = dest.getFileNameWithoutExtension();
        presetIndex = -1;
        return Result::ok();
    }
    Result openPreset(const File &file) {
        if (file.hasFileExtension("ns4p"))
            return openArtist(file);
        if (!file.hasFileExtension("emberpreset") || !file.existsAsFile() || file.getSize() > 1048576)
            return Result::fail("Choose an Ember Stage .emberpreset file.");
        auto xml = XmlDocument::parse(file.loadFileAsString());
        if (!xml || !xml->hasTagName("Ember") || xml->getIntAttribute("version") != 1 ||
            !xml->hasAttribute("first") || !xml->hasAttribute("second"))
            return Result::fail("Invalid or unsupported Ember preset.");
        if (xml->hasAttribute("artist")) {
            EditState check;
            if (!check.restore(*xml, libraryPaths()))
                return Result::fail("Missing sample or invalid Program edits");
            const auto f = artistFolder().getChildFile(xml->getStringAttribute("artist"));
            if (f == File{} || (isInit(f) ? (f == whiteProgram() && !hasInit() && check.paths[0].isEmpty())
                                          : !f.isAChildOf(artistFolder()) || !f.hasFileExtension("ns4p") ||
                                                !f.existsAsFile()))
                return Result::fail("Artist Program missing");
        } else
            for (auto key : {"file", "fileB", "fileS"}) {
                if (!xml->hasAttribute(key))
                    return Result::fail("Missing sound slot.");
                auto path = libraryPaths().resolve(xml->getStringAttribute(key));
                if (path.isEmpty() || (String(key) == "fileS" && path == "@empty"))
                    continue;
                if (!File::isAbsolutePath(path) ||
                    !File(path).hasFileExtension(String(key) == "fileS" ? "nsmp;nsmp3;nsmp4" : "npno") ||
                    !File(path).existsAsFile())
                    return Result::fail("Missing or invalid sound file\n" + path);
            }
        for (auto key : ids)
            if (!std::isfinite(xml->getDoubleAttribute(key)))
                return Result::fail("Invalid parameter.");
        xml->setAttribute("presetIndex", -1);
        xml->setAttribute("preset", file.getFileNameWithoutExtension());
        return applyProgram(*xml, false, -1, -1, -1, file.getFullPathName());
    }
    bool isBusesLayoutSupported(const BusesLayout &b) const override {
        if (b.outputBuses.size() == 1)
            return b.getMainInputChannelSet().isDisabled() &&
                   (b.getMainOutputChannelSet() == AudioChannelSet::stereo() ||
                    b.getMainOutputChannelSet() == AudioChannelSet::canonicalChannelSet(4));
        return b.outputBuses.size() == 2 && b.getMainOutputChannelSet() == AudioChannelSet::stereo() &&
               (b.outputBuses[1].isDisabled() || b.outputBuses[1] == AudioChannelSet::stereo());
    }
    void prepareToPlay(double sr, int) override {
        const ScopedLock audio(getCallbackLock());
        renderPool.prepare();
        outgoing.ensureSize(32768);
        localEvents.ensureSize(4096);
        rate = sr;
        reset();
    }
    void releaseResources() override {
        const ScopedLock audio(getCallbackLock());
        reset();
    }
    void reset() override {
        outputStage.reset(rate);
        if (artist)
            em_program_event(artist, 176, 120, 0);
        for (auto &c : morph)
            c = 0;
        stick = -1;
        tap = {};
        pedals.reset();
        panicOutput = true;
        for (auto &s : packets)
            s = {};
        keyboard.reset();
        cancelTails();
        clearLights();
    }
    void processBlock(AudioBuffer<float> &buffer, MidiBuffer &midi) override {
        ScopedNoDenormals no;
        const int n = buffer.getNumSamples();
        if (!artist || buffer.getNumChannels() < 2 || !n) {
            buffer.clear();
            midi.clear();
            return;
        }
        if (panic.exchange(false))
            reset();
        outgoing.clear();
        localEvents.clear();
        keyboard.processNextMidiBuffer(localEvents, 0, n, true);
        sendPanelChanges();
        externBegin(outgoing);
        auto routes = midiRoutes();
        float p[6];
        for (int i = 0; i < 6; i++)
            p[i] = knobs[i]->get();
        float tempo = 0.f; // No host tempo: use the saved Program clock.
        double ppq = std::numeric_limits<double>::quiet_NaN();
        bool running = false;
        if (auto *head = getPlayHead())
            if (auto pos = head->getPosition()) {
                if (auto bpm = pos->getBpm(); bpm && std::isfinite(*bpm))
                    tempo = (float)*bpm;
                if (auto beat = pos->getPpqPosition()) {
                    ppq = *beat;
                    running = pos->getIsPlaying();
                }
            }
        auto syncProgram = [&]() {
            auto x = capture(panel);
            if (int s = solo.load(); s >= 0 && s < 7) {
                x.masks[x.scene] = 1 << s;
                for (int i = 0; i < 7; i++)
                    if (i != s)
                        x.levels[i] = 0;
            }
            em_program_config(artist, &x, rate, p, tempo);
            if (!x.rotary)
                em_program_event(artist, 176, 108, bypassFast.load() ? 127 : 0);
        };
        int8_t values[soundCount];
        for (int i = 0; i < soundCount; ++i)
            values[i] = (int8_t)sound[i].load();
        auto applySound = [&](Artist *voice) {
            em_sound(voice, values);
            em_organ_sound(voice, (uint8_t)values[tonewheelMode], (uint8_t)values[clickLevel]);
        };
        if (audition && previewState != Preview::ready)
            releaseAudition();
        if (audition) {
            applySound(audition->voice);
            em_program_config(audition->voice, &auditionPanel, rate, auditionParams, tempo);
        }
        routes.configure(artist);
        if (audition)
            routes.configure(audition->voice);
        applySound(artist);
        syncProgram();
        em_transport(artist, ppq, running, pedalBpm.load());
        for (auto &t : tails)
            if (t.active)
                em_tail_transport(t.voice, ppq, running, tempo);
        lastSpace = p[4];
        auto control = [&](uint8 status, uint8 key, uint8 value) {
            em_program_event(artist, status, key, value);
            if (audition)
                em_program_event(audition->voice, status, key, value);
        };
        if (int pitch = stick.exchange(-1); pitch >= 0)
        {
            sendDevice(224, (uint8)(pitch & 127), (uint8)(pitch >> 7));
            if (localOn) {
                em_local_event(artist, 224, (uint8)(pitch & 127), (uint8)(pitch >> 7));
                if (audition)
                    em_local_event(audition->voice, 224, (uint8)(pitch & 127), (uint8)(pitch >> 7));
            }
        }
        for (int i = 0; i < 3; ++i) {
            int v = morph[i].load();
            if (previousMorph[i] != v)
                sendDevice(i == 1 ? 208 : 176, (uint8)(i == 1 ? v : i ? 11 : 1), (uint8)(i == 1 ? 0 : v));
        }
        control(176, 1, (uint8)morph[0].load());
        control(208, (uint8)morph[1].load(), 0);
        control(176, 11, (uint8)morph[2].load());
        const bool quad = buffer.getNumChannels() >= 4 && getTotalNumOutputChannels() >= 4;
        lastOutputs = output.resolve(applied.outputs);
        const bool metering = mixerVisible.load(std::memory_order_relaxed);
        float peaks[7];
        em_layer_peaks(artist, metering ? peaks : nullptr);
        if (metering)
            for (int i = 0; i < 7; ++i)
                if (peaks[i] > layerPeak[i].load(std::memory_order_relaxed))
                    layerPeak[i].store(peaks[i], std::memory_order_relaxed);
        float scratch[2][512];
        int at = 0;
        auto emit = [&](int end) {
            while (end > at) {
                int count = jmin(512, end - at);
                float *channels[] = {buffer.getWritePointer(0, at), buffer.getWritePointer(1, at),
                                    quad ? buffer.getWritePointer(2, at) : scratch[0],
                                    quad ? buffer.getWritePointer(3, at) : scratch[1]};
                em_mix_outputs(artist, channels, count, p[0], p[4], lastOutputs.data(), quad, renderPool.get());
                externArp(outgoing, at);
                mixTails(channels, count, p[0], quad);
                at += count;
            }
        };
#include "midi_process.h"
        emit(n);
        tap.frames += n;
        clockInfo = em_clock_info(artist);
        if (view.load(std::memory_order_relaxed) == studioView)
            for (uint32 i = 0; i < 3; ++i) {
                synthMotion[i].store(em_synth_motion(artist, i), std::memory_order_relaxed);
                vibratoMotion[i].store(em_vibrato_motion(artist, i), std::memory_order_relaxed);
            }
        midi.clear();
        midi.addEvents(outgoing, 0, n, 0);
        outputStage.process(buffer, quad ? 4 : 2, output);
        for (int c = 0; c < buffer.getNumChannels(); ++c) {
            if (c >= (quad ? 4 : 2)) {
                buffer.clear(c, 0, n);
                continue;
            }
            if (c < 2 && (metering || view.load(std::memory_order_relaxed) == studioView)) {
                const float peak = buffer.getMagnitude(c, 0, n);
                if (peak > studioPeak[c].load(std::memory_order_relaxed))
                    studioPeak[c].store(peak, std::memory_order_relaxed);
            }
        }
    }
};
AudioProcessor *JUCE_CALLTYPE createPluginFilter() {
    return new Piano();
}
class Face final : public AudioProcessorEditor, private Timer, public FileDragAndDropTarget {
#ifdef EMBER_PANEL_TEST
    friend int main(int, char **);
    friend int timeSynthSwitches(Piano &);
#endif
    Piano &p;
    std::unique_ptr<FileChooser> browser;
    int drag = -1, held = -1;
    float from = 0;
    bool sliding = false;
    Point<float> local(const MouseEvent &e) const {
        return {1200.f * e.position.x / getWidth(), 672.f * e.position.y / getHeight() - 52};
    }
    static bool black(int n) { return MidiMessage::isMidiNoteBlack(n); }
    int note(Point<float> a) const { return modelNote(a); }
    int knob(Point<float> a) const { return modelKnob(a); }
    int slider = -1;
    String splitName(int i) const {
        return i ? MidiMessage::getMidiNoteName(Piano::points[i], true, true, 4) : "Off";
    }
    void toggleScene() {
        if (p.programReady())
            automate(Piano::sceneParam, 1 - p.scene.load());
    }
    int stripAt(Point<float> a) const { return modelAt(a); }
    void slide(Point<float> a) {
        if (slider >= 60 && slider <= 62) {
            auto box = morphBox(slider - 60);
            automate(Piano::morphParam + slider - 60,
                     jlimit(0, 127, roundToInt((a.x - box.getX()) * 127 / box.getWidth())), true);
            return;
        }
        if (slider >= 47 && slider < 54) {
            int i = slider - 47;
            auto t = artistTrack(i);
            float v = onModel ? (536.f + grip - a.transformedBy(projection().inverted()).y) / 194.f
                              : (t.getBottom() + grip - a.y) / t.getHeight();
            int val = jlimit(0, 100, roundToInt(v * 100));
            if (assignMorph >= 0) {
                int base = meterLevelBase(i, p.level(i).load());
                editWrite(levelsAt[i] + 7 + 8 * assignMorph, 8, 127 + meterLevelBase(i, val) - base);
                flash("MORPH",
                      String(partName[i]) + " " + String(p.level(i).load()) + " -> " + String(val) + "%");
                commitPatch();
            } else {
                automate(Piano::levelParam + i, val, true);
                if (sectionEdit)
                    for (int k = 0; k < 7; k++)
                        if (sectionMask(k) == sectionMask(i))
                            automate(Piano::levelParam + k, val, true);
                flash(partName[i], String(val) + "%");
            }
            return;
        }
        if (onModel)
            modelSlide(a);
    }
    void selectStrip(int i, Point<float> a) {
        if (i >= 70)
            return mixerAction(i);
        if (i >= 60 && i < 63) {
            slider = i;
            slide(a);
            return;
        }
        if (i < 40 || i >= 54 || !p.programReady() || generation != p.generation)
            return;
        recorded = shifted = false;
        int index = (i - 40) % 7;
        focusLayer(index);
        if (i >= 47) {
            if (!p.artistPanel().kinds[index])
                return;
            slider = i;
            float diff = a.y - mixerFaderY(index);
            if (std::abs(diff) < 8)
                grip = diff;
            slide(a);
        } else if (p.artistPanel().kinds[index]) {
            rememberLayer(p.scene.load());
            p.layers[p.scene.load()].fetch_xor(1 << index);
        } else {
            const ScopedValueSetter<bool> add(addLayer, true);
            layerButton(index, false);
            commitPatch();
        }
    }
#include "stage_ui.h"
#include "stage_settings.h"
#include "stage_learn.h"
#include "stage_studio.h"
    void touch(int n, float y) {
        if (n == held)
            return;
        if (held >= 0)
            p.keyboard.noteOff(1, held, 0);
        held = n;
        if (n >= 0)
            p.keyboard.noteOn(1, n,
                              jlimit(.1f, 1.f, .2f + .8f * (y - keyArea(n).getY()) / keyArea(n).getHeight()));
    }
    bool keyLit[128]{}, pedalLit = false;
    int lastSlider = -1, lastVelocity = -1, lastDrag = -1;
    std::array<int, 25> lastMode{};
    float previous[6]{};
    void timerCallback() override {
        finishImport();
        checkWindowSize();
        if (pending)
            commitPatch();
        bool edited = syncEditor();
        if (stPicker && (view != studioView || !studioPickerValid()))
            studioClosePicker();
        if (panelDisplay.isVisible() && !panelDisplay.valid())
            panelDisplay.close();
        controllerTick();
        if (libraryView.isVisible() && !libraryView.valid())
            libraryView.close();
        auto now = Time::getMillisecondCounterHiRes();
        if (now >= catalogPoll) {
            catalogPoll = now + 1000.;
            if (catalog.refresh()) {
                libraryView.catalogChanged();
                edited = true;
            }
        }
        edited |= meterBlinkChanged(now);
        p.mixerVisible.store(view == 0 && !dockZones && isShowing(), std::memory_order_relaxed);
        if (view == 0)
            mixerMeters();
        if (view == studioView) {
            studioInfo();
            studioMeters();
            studioMotion(now);
        }
        edited |= bankMode == BankMode::store && lastPreview != p.previewState;
        lastPreview = p.previewState.load();
        if (fxTapBus >= 0 && now - fxLastTap < 200.)
            edited = true;
        if (taps && now - lastTap < 250.)
            edited = true;
        if (flashTop.isNotEmpty() && Time::getMillisecondCounterHiRes() > flashUntil) {
            flashTop.clear();
            edited = true;
        }
        std::array<int, 25> mode = {p.scene.load(), p.layers[p.scene.load()].load(), p.rotary.load(),
                                    p.drive.load()};
        for (int i = 0; i < 7; i++)
            mode[4 + i] = p.level(i).load();
        for (int i = 0; i < 9; i++)
            mode[11 + i] = p.bars[i].load();
        for (int i = 0; i < 3; i++)
            mode[20 + i] = p.morph[i].load();
        mode[23] = p.bypassFast.load();
        mode[24] = (int)p.clockInfo.load();
        auto title = p.currentPreset();
        bool dirty = pedalDisplayChanged() || edited || lastPreset != title || lastOctaves != p.octaveLabels.load() ||
                     view != p.view.load() || pedalLit != p.pedal.load() ||
                     lastVelocity != p.velocity.load() || lastSlider != slider || lastDrag != drag ||
                     mode != lastMode;
        if (drag < 0 && !sliding && slider < 0 && view != p.view.load()) {
            view = p.view.load();
            settingsReset = false;
            setWantsKeyboardFocus(view == settingsView);
            if (view == settingsView && settingsTab == systemTab)
                refreshBanks();
        }
        lastMode = mode;
        pedalLit = p.pedal.load();
        lastVelocity = p.velocity.load();
        lastPreset = title;
        lastOctaves = p.octaveLabels.load();
        lastSlider = slider;
        lastDrag = drag;
        for (int i = 0; i < 6; i++) {
            const auto v = p.knobs[i]->get();
            dirty |= previous[i] != v;
            previous[i] = v;
        }
        for (int i = 21; i <= 108; i++) {
            const auto lit = p.lights[i].load();
            dirty |= keyLit[i] != lit;
            keyLit[i] = lit;
        }
        if (dirty)
            repaint();
    }

  public:
    explicit Face(Piano &owner) : AudioProcessorEditor(owner), p(owner) {
        view = p.view.load();
        setWantsKeyboardFocus(view == settingsView);
        if (view == settingsView)
            refreshBanks();
        addChildComponent(libraryView);
        addChildComponent(exactValue);
        addChildComponent(panelDisplay);
        panelDisplay.setBounds(0, 52, 1200, 620);
        exactValue.onEscapeKey = [this] { closeContext(); };
        exactValue.onReturnKey = [this] {
            if (!contextId || exactValue.getText().isEmpty()) return;
            int id = contextId, v = exactValue.getText().getIntValue();
            closeContext();
            syncEditor();
            if (generation == contextGeneration && contextFocus == Piano::encodeFocus(uiFocus()) && p.programReady())
                setPanelValue(id,jmin(127,v));
        };
        setResizable(true, false);
        setResizeLimits(840, 470, 2400, 1344);
        getConstrainer()->setFixedAspectRatio(1200. / 672.);
        const int width = defaultWindowWidth();
        setSize(width, windowHeight(width));
        startTimerHz(30);
    }
    ~Face() override {
        p.mixerVisible = false;
        studioUp();
        p.mappings->listen = -1;
        finishAutomation();
        if (bankMode == BankMode::store)
            p.stopPreview();
        if (activeId == 234)
            p.stick = 8192;
        p.solo = -1;
        touch(-1, 0);
        if (drag >= 0 && drag < 6)
            p.knobs[drag]->endChangeGesture();
    }
    void paint(Graphics &g) override {
        syncEditor();
        g.fillAll(Colours::black);
        g.addTransform(AffineTransform::scale(getWidth() / 1200.f, getHeight() / 672.f));
        g.setImageResamplingQuality(Graphics::highResamplingQuality);
        paintToolbar(g);
        g.addTransform(AffineTransform::translation(0, 52));
        g.reduceClipRegion(0, 0, 1200, 620);
        if (view == settingsView)
            paintSettings(g);
        else if (view == studioView)
            studioLayout(&g);
        else
            paintStage(g);
        paintContext(g);
        paintLearning(g);
    }
    void mouseMove(const MouseEvent &e) override {
        auto a = local(e);
        if (contextId) { contextPoint = a; repaint(); return; }
        if (view == settingsView)
            return settingsHover(a);
        if (view == studioView) return studioHover(a);
        if (view == 0) {
            if (dockZones && a.y >= 392) {
                mixHoverAt(zoneHoverAt(a));
                return setMouseCursor(zoneCursor(a));
            }
            mixHoverAt(a.y >= 424 ? mixerAt(a) : -1);
            if (mixHover >= 47 && mixHover < 54)
                return setMouseCursor(MouseCursor::UpDownResizeCursor);
        }
        if (view == 1 && a.y >= 400 && a.y < 424)
            return setMouseCursor(MouseCursor::LeftRightResizeCursor);
        setMouseCursor((knob(a) >= 0 || inTrack(a))
                           ? MouseCursor::UpDownResizeCursor
                           : (hardwareAt(a) >= 0 || toolbarAt(a) >= 0 || stripAt(a) >= 0 || note(a) >= 0
                                  ? MouseCursor::PointingHandCursor
                                  : MouseCursor::NormalCursor));
    }
    void mouseDown(const MouseEvent &e) override {
        auto a = local(e);
        // Panic stays accessible during loading, MIDI Learn and popup selection.
        if (toolbarAt(a) == 2)
            return useToolbar(2);
        if (panelDisplay.isVisible())
            panelDisplay.close();
        if (learnId) {
            if (conflict && SBox(740,14,106,27).contains(a)) finishLearn(true);
            else stopLearn();
            return;
        }
        if (contextId) {
            syncEditor();
            if (contextGeneration != generation || contextFocus != Piano::encodeFocus(uiFocus()) || !p.programReady()) return closeContext();
            return contextInput(a);
        }
        if (a.y < 0) {
            if (stPicker) studioClosePicker();
            if (scopeBox().contains(a.translated(0, 52)) && libraryView.programPage() != Library::artists) {
                libraryView.leaveCollection();
                return repaint();
            }
            if (toolbarAt(a) == starButton && e.mods.isPopupMenu())
                return libraryView.open(Library::favorites);
            useToolbar(toolbarAt(a));
            return;
        }
        if (view == settingsView) {
            if (settingsTab == velocityTab && velocityBox().expanded(9).contains(a))
                return startVelocity(a, e.mods);
            if (settingsTab == mappingTab && e.mods.isPopupMenu()) {
                auto page = settingsPage();
                for (int i=0;i<4;++i)
                    if (settingsRow(i).contains(a) && page.rows[i].kind == Setting::select) {
                        page.rows[i].change(0);
                        removeMapping(mapSlot);
                        return;
                    }
                return;
            }
            return settingsInput(a, 0, e.mods.isShiftDown());
        }
        syncEditor();
        if (view == studioView) return studioDown(a, e);
        if (view == 0 && dockZones && a.y >= 392)
            return zoneDown(a);
        if (e.mods.isPopupMenu()) {
            const int target = mappedId(a, e.mods.isShiftDown());
            if (Piano::destination(target)) return openContext(target,a);
        }
        onModel = a.y < 424;
        grip = 0;
        if (startHardware(e, a))
            return;
        if (int i = stripAt(a); i >= 0) {
            if (i == 26 || i == 28) {
                if (p.programReady() && generation == p.generation) {
                    undoPatch(i == 28);
                    commitPatch();
                }
                return;
            }
            if (i == 27) {
                toggleScene();
                return;
            }
            if (p.programReady())
                selectStrip(i, a);
            return;
        }
        if (a.y < 54)
            return;
        drag = knob(a);
        if (drag == 6) {
            from = p.drive.load() / 127.f;
            return;
        }
        if (drag >= 0) {
            recorded = false;
            from = p.knobs[drag]->get();
            p.knobs[drag]->beginChangeGesture();
            return;
        }
        if (note(a) >= 0) {
            sliding = true;
            touch(note(a), a.y);
        }
    }
    void mouseDrag(const MouseEvent &e) override {
        if (contextId || learnId) return;
        if (view == settingsView) {
            if (curveDrag >= 0 && settingsTab == velocityTab) dragVelocity(local(e), e.mods.isShiftDown());
            return;
        }
        if (view == studioView) return studioDrag(local(e), e);
        if (view == 0 && dockZones && zoneDrag >= 0)
            return zoneMove(local(e));
        if (slider >= 0) {
            if (p.programReady() && generation == p.generation)
                slide(local(e));
            return;
        }
        auto a = local(e);
        if (dragHardware(a, e))
            return;
        if (drag == 6) {
            automate(Piano::driveParam, jlimit(0, 127,
                             roundToInt(127.f * (from - e.getDistanceFromDragStartY() /
                                                            (e.mods.isShiftDown() ? 1100.f : 170.f)))), true);
            flash("ROTARY DRIVE", String(p.drive.load()));
            return;
        }
        if (drag >= 0)
            setMacro(drag, jlimit(
                0.f, 1.f, from - e.getDistanceFromDragStartY() / (e.mods.isShiftDown() ? 1100.f : 170.f)));
        if (drag == 0)
            flash("MASTER LEVEL", String(roundToInt(p.knobs[0]->get() * 100)) + "%");
        if (sliding)
            touch(note(a), a.y);
    }
    void mouseUp(const MouseEvent &e) override {
        zoneDrag = -1;
        bool studioGesture = view == studioView && stDrag.kind != SK::none;
        studioUp();
        if (studioGesture) {
            studioHover(local(e));
            repaint();
        }
        if (curveDrag >= 0) {
            curveDrag = -1;
            settingsPointer = local(e);
            repaint();
        }
        finishAutomation();
        endHardware();
        slider = -1;
        if (drag >= 0 && drag < 6)
            p.knobs[drag]->endChangeGesture();
        sliding = false;
        drag = -1;
        touch(-1, 0);
    }
    bool keyPressed(const KeyPress &key) override {
        if (key == KeyPress(KeyPress::escapeKey)) {
            if (stPicker) { studioClosePicker(); return true; }
            if (learnId) { stopLearn(); return true; }
            if (contextId) { closeContext(); return true; }
            if (view == studioView && stSplitOpen) { toggleStudioSplit(); return true; }
            if (view == studioView && stPage != stEffects) { showStudioPage(stEffects); return true; }
            if (!view && (dockZones || dockSound)) { showDock(false, false); return true; }
            if (assignMorph >= 0) {
                assignMorph = lockedSource = -1;
                flashTop.clear();
                repaint();
                return true;
            }
        }
        if (view == settingsView && key == KeyPress(KeyPress::escapeKey)) {
            if (settingsReset) {
                settingsReset = false;
                repaint();
            } else
                useToolbar(previousView == studioView ? studioButton : previousView);
            return true;
        }
        return false;
    }
    void mouseDoubleClick(const MouseEvent &e) override {
        if (view == settingsView && settingsTab == velocityTab && !e.mods.isPopupMenu() &&
            !contextId && !learnId && velocityBox().expanded(9).contains(local(e)))
            return doubleVelocity(local(e));
        if (view == settingsView || e.mods.isPopupMenu() || contextId || learnId)
            return;
        if (view == studioView) return studioDouble(local(e));
        int id = hardwareAt(local(e));
        if (id >= 131 && id <= 133 && !e.mods.isShiftDown() && canUseHardware(id))
            return lockMorph(id-131);
        const int hit = stripAt(local(e));
        if (hit >= 60 && hit <= 62) {
            automate(Piano::morphParam + hit - 60, 0);
            return;
        }
        int i = knob(local(e));
        if (i == 6) {
            automate(Piano::driveParam, 20);
            return;
        }
        if (i >= 0) {
            auto *q = p.knobs[i];
            q->beginChangeGesture();
            setMacro(i, defaults[i]);
            q->endChangeGesture();
        }
    }
    bool isInterestedInFileDrag(const StringArray &paths) override {
        return !paths.isEmpty() && paths.size() <= 8192 &&
               std::all_of(paths.begin(), paths.end(), [](const String &path) {
                   return File::isAbsolutePath(path) && (acceptsImport(File(path)) || File(path).isDirectory());
               });
    }
    void filesDropped(const StringArray &files, int x, int y) override {
        if (isInterestedInFileDrag(files)) {
            libraryView.close();
            const File first(files[0]);
            if (files.size() != 1 || !first.hasFileExtension("npno;nsmp;nsmp3;nsmp4"))
                return startImport(files);
            // Capture the target before the worker starts. Do not refocus another layer on completion.
            if (view == settingsView)
                return startImport(files);
            Point<float> a{1200.f * x / getWidth(), 672.f * y / getHeight() - 52};
            if (!p.programReady())
                return startImport(files);
            syncEditor();
            const bool sample = !first.hasFileExtension("npno");
            int target = sample ? synUI() : pnoLayer;
            if (view == studioView) {
                int layer = studioLayerAt(a);
                if (layer >= 0 && (sample ? isSyn(layer) : layer < 2)) target = layer;
                return startImport(files, target);
            }
            const int id = hardwareAt(a);
            for (int i = 0; i < 7; ++i)
                if ((sample ? isSyn(i) : i < 2) &&
                    (id == switches[i] || id == faders[i] ||
                     (!view && !dockSound && (dockZones ? zoneLane(i) : mixerStrip(i)).contains(a))))
                    target = i;
            startImport(files, target);
        }
    }
};
AudioProcessorEditor *Piano::createEditor() {
    return new Face(*this);
}

#if JUCE_WINDOWS
#define NOGDI
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif
Rectangle<float> Face::visibleEditorArea() const {
    auto *top = getTopLevelComponent();
    auto visible = top->getLocalBounds().toFloat();
#if JUCE_WINDOWS
    // Live can leave JUCE's wrapper at the requested size even when the
    // native host frame is smaller. Compare both HWNDs in the same units.
    auto child = static_cast<HWND>(getPeer()->getNativeHandle());
    if ((GetWindowLongPtrW(child, GWL_STYLE) & WS_CHILD) != 0) {
        auto parent = GetParent(child);
        RECT inner{}, outer{};
        POINT origin{};
        if (GetClientRect(child, &inner) && GetClientRect(parent, &outer) &&
            inner.right > 0 && inner.bottom > 0 &&
            ClientToScreen(child, &origin) && ScreenToClient(parent, &origin)) {
            const auto w = visible.getWidth() * (outer.right - origin.x) / inner.right;
            const auto h = visible.getHeight() * (outer.bottom - origin.y) / inner.bottom;
            visible = visible.getIntersection({0.f, 0.f, w, h});
        }
    }
#endif
    return getLocalArea(top, visible).getIntersection(getLocalBounds().toFloat());
}
