// A synchronous fork/join per independent span. MIDI, transport, mixing and
// shared returns stay on the host thread. The worker owns no program memory.
struct RenderDispatch {
    using Render = void (*)(void *);
    void *context;
    void (*invoke)(void *, Render, void *const *, size_t, size_t);
    // Reserve voice workers from the end. Only the prefix runs whole strips.
    void (*split)(void *, Render, void *, Render, void *);
    void *voices[3]{};
};

class RenderPool {
    using Render = RenderDispatch::Render;
    struct alignas(64) Worker final : juce::Thread {
        enum State : int { idle, queued, running, stopping };
        std::atomic<int> state{idle};
        Render render = nullptr;
        void *job = nullptr;

        Worker() : juce::Thread("Ember layer") {}
        void run() override {
            juce::ScopedNoDenormals no;
            for (;;) {
                state.wait(idle, std::memory_order_acquire);
                int expected = queued;
                if (state.compare_exchange_strong(expected, running, std::memory_order_acquire)) {
                    render(job);
                    state.store(idle, std::memory_order_release);
                    state.notify_one();
                } else if (expected == stopping) {
                    return;
                }
            }
        }
        void submit(Render fn, void *data) noexcept {
            render = fn;
            job = data;
            state.store(queued, std::memory_order_release);
            state.notify_one();
        }
        void reclaim() noexcept {
            // A sleeping or preempted worker may not have started yet.
            // Only the successful claimant may dereference the job.
            int expected = queued;
            if (state.compare_exchange_strong(expected, idle, std::memory_order_acq_rel))
                render(job);
        }
        void finish() noexcept {
            state.wait(running, std::memory_order_acquire);
            job = nullptr;
        }
        ~Worker() override {
            state.store(stopping, std::memory_order_release);
            state.notify_one();
            stopThread(-1);
        }
    };
    std::array<Worker, 6> workers;
    size_t count = 0;
    static void invoke(void *ctx, Render fn, void *const *jobs, size_t n, size_t reserved) noexcept {
        auto &p = *static_cast<RenderPool *>(ctx);
        const size_t helpers = std::min(p.count - reserved, n - 1);
        for (size_t i = 0; i < helpers; ++i)
            p.workers[i].submit(fn, jobs[i]);
        for (size_t i = helpers; i < n; ++i)
            fn(jobs[i]);
        for (size_t i = 0; i < helpers; ++i)
            p.workers[i].reclaim();
        for (size_t i = 0; i < helpers; ++i)
            p.workers[i].finish();
    }
    static void split(void *ctx, Render secondary, void *tail, Render primary, void *head) noexcept {
        auto &worker = *static_cast<Worker *>(ctx);
        worker.submit(secondary, tail);
        primary(head);
        worker.reclaim();
        worker.finish();
    }
    RenderDispatch dispatch{this, invoke, split};

public:
    void prepare() {
        const auto limit = juce::SystemStats::getEnvironmentVariable("EMBER_RENDER_THREADS", "7").getIntValue();
        const int threads = juce::jlimit(1, 7, std::min(limit, juce::SystemStats::getNumPhysicalCpus()));
        while (count + 1 < (size_t)threads && workers[count].startThread(juce::Thread::Priority::high))
            ++count;
        for (size_t i = 3; i < count; ++i)
            dispatch.voices[i - 3] = &workers[i];
    }
    const RenderDispatch *get() const noexcept { return count ? &dispatch : nullptr; }
};
