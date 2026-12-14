use crate::{cube::*, fit::System};
use BufferUsages as U;
use anyhow::{Result, ensure};
use wgpu::{util::DeviceExt, *};
pub struct Gpu {
    device: Device,
    queue: Queue,
}
impl Gpu {
    pub fn new() -> Result<Self> {
        let instance = Instance::new(&InstanceDescriptor {
            backends: Backends::VULKAN,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))?;
        let info = adapter.get_info();
        ensure!(
            info.device_type != DeviceType::Cpu && info.backend == Backend::Vulkan,
            "requires a hardware Vulkan adapter"
        );
        eprintln!("Vulkan {} ({})", info.name, info.driver_info);
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            required_features: adapter.features() & Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))?;
        Ok(Self { device, queue })
    }
    fn init<T: bytemuck::Pod>(&self, data: &[T], usage: U) -> Buffer {
        self.device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(data),
            usage,
        })
    }
    fn alloc(&self, size: u64, usage: U) -> Buffer {
        self.device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    }
    fn kernel(&self, code: &str) -> ComputePipeline {
        let module = self.device.create_shader_module(ShaderModuleDescriptor {
            label: None,
            source: ShaderSource::Wgsl(code.into()),
        });
        self.device
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            })
    }
    fn bind(&self, p: &ComputePipeline, buffers: &[&Buffer]) -> BindGroup {
        let entries: Vec<_> = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        self.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &p.get_bind_group_layout(0),
            entries: &entries,
        })
    }
    fn read<T: bytemuck::Pod>(&self, src: &Buffer) -> Result<Vec<T>> {
        let buf = self.alloc(src.size(), U::COPY_DST | U::MAP_READ);
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(src, 0, &buf, 0, src.size());
        self.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..)
            .map_async(MapMode::Read, move |r| tx.send(r).unwrap());
        self.device.poll(PollType::wait_indefinitely())?;
        rx.recv()??;
        let mapped = buf.slice(..).get_mapped_range();
        Ok(bytemuck::cast_slice(&mapped).to_vec())
    }
    pub fn solve(&self, s: &System, iters: usize) -> Result<Vec<Pixel>> {
        let pipeline = self.kernel(include_str!("../shaders/solve.wgsl"));
        let matrix = self.init(&s.matrix, U::STORAGE);
        let offsets = self.init(&s.offsets, U::STORAGE);
        let rhs = self.init(&s.rhs, U::STORAGE);
        let a = self.init(&s.initial, U::STORAGE);
        let b = self.alloc(a.size(), U::STORAGE);
        let u = self.init(&s.initial, U::STORAGE | U::COPY_SRC);
        let groups = [(&a, &b), (&b, &a)]
            .map(|(x, y)| self.bind(&pipeline, &[&matrix, &offsets, &rhs, x, y, &u]));
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            for k in 0..iters {
                pass.set_bind_group(0, &groups[k % 2], &[]);
                pass.dispatch_workgroups((s.initial.len() as u32).div_ceil(128), 1, 1);
            }
        }
        self.queue.submit([enc.finish()]);
        self.read(&u)
    }
    pub fn apply(&self, c: &Cube, input: &[Pixel], bench: bool) -> Result<Vec<Pixel>> {
        ensure!(
            !input.is_empty() && input.len() <= 8388608 && c.n <= 203,
            "GPU batch or cube too large or empty"
        );
        let pipeline = self.kernel(concat!(
            include_str!("../shaders/apply.wgsl"),
            include_str!("../shaders/cubic.wgsl")
        ));
        let lut = self.init(
            &c.data.iter().copied().map(pack).collect::<Vec<_>>(),
            U::STORAGE,
        );
        let src = self.init(input, U::STORAGE);
        let dst = self.alloc(src.size(), U::STORAGE | U::COPY_SRC);
        let params = self.init(
            &[c.n as u32, c.shaped as u32, c.cubic as u32, 0],
            U::UNIFORM,
        );
        let group = self.bind(&pipeline, &[&lut, &src, &dst, &params]);
        let mut enc = self.device.create_command_encoder(&Default::default());
        let runs = if bench { 60 } else { 1 };
        ensure!(
            !bench || self.device.features().contains(Features::TIMESTAMP_QUERY),
            "device has no GPU timestamps"
        );
        let queries = bench.then(|| {
            self.device.create_query_set(&QuerySetDescriptor {
                label: None,
                ty: QueryType::Timestamp,
                count: runs * 2,
            })
        });
        for i in 0..runs {
            let writes = queries.as_ref().map(|q| ComputePassTimestampWrites {
                query_set: q,
                beginning_of_pass_write_index: Some(i * 2),
                end_of_pass_write_index: Some(i * 2 + 1),
            });
            let mut pass = enc.begin_compute_pass(&ComputePassDescriptor {
                label: None,
                timestamp_writes: writes,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups((input.len() as u32).div_ceil(256), 1, 1);
        }
        if let Some(q) = queries {
            let times = self.alloc(runs as u64 * 16, U::QUERY_RESOLVE | U::COPY_SRC);
            enc.resolve_query_set(&q, 0..runs * 2, &times, 0);
            self.queue.submit([enc.finish()]);
            let stamps = self.read::<u64>(&times)?;
            let mut ms: Vec<_> = stamps
                .as_chunks::<2>()
                .0
                .iter()
                .skip(10)
                .map(|t| (t[1] - t[0]) as f64 * self.queue.get_timestamp_period() as f64 * 1e-6)
                .collect();
            ms.sort_by(f64::total_cmp);
            println!(
                "GPU {} pixels, 50 runs: median {:.4} ms, p95 {:.4} ms",
                input.len(),
                (ms[24] + ms[25]) * 0.5,
                ms[47]
            );
        } else {
            self.queue.submit([enc.finish()]);
        }
        self.read(&dst)
    }
}

impl Gpu {
    pub fn refine(
        &self,
        grid: &crate::refine::Grid,
        cfg: crate::refine::Settings,
    ) -> Result<Vec<Pixel>> {
        let coeff = [cfg.curvature, cfg.fidelity, cfg.anchor, cfg.coupling];
        ensure!(
            (1..=500).contains(&cfg.iterations)
                && (0.0..=1000.).contains(&cfg.protect)
                && (0.0..=1.).contains(&cfg.primaries)
                && (0.0..=100.).contains(&cfg.gradient)
                && coeff.iter().all(|v| (0.0..=100.).contains(v)),
            "invalid refinement settings"
        );
        let settings = self.init(&coeff, U::UNIFORM);
        let dims = self.init(&grid.shape, U::UNIFORM);
        let total = self.init(
            &[
                cfg.iterations as f32,
                cfg.gradient,
                cfg.primaries,
                cfg.protect,
            ],
            U::UNIFORM,
        );
        let base = self.init(&grid.base, U::STORAGE);
        let a = self.init(&grid.base, U::STORAGE | U::COPY_SRC);
        let b = self.alloc(base.size(), U::STORAGE | U::COPY_SRC);
        let state = self.alloc(2 * base.size(), U::STORAGE);
        let vertices = self.init(&grid.indices, U::STORAGE);
        let weights = self.init(&grid.weights, U::STORAGE);
        let targets = self.init(&grid.targets, U::STORAGE);
        let starts = self.init(&grid.starts, U::STORAGE);
        ensure!(
            grid.links.len() <= 16777216,
            "transpose exceeds device buffer budget"
        );
        let links = self.init(&grid.links, U::STORAGE);
        let [error, deriv, grad] = [(); 3].map(|_| self.alloc(targets.size(), U::STORAGE));
        let flags = format!("const spline={};\nconst low={};\n", grid.cubic, grid.low);
        let residual = self.kernel(
            &(flags.clone()
                + include_str!("../shaders/residual.wgsl")
                + include_str!("../shaders/cubic.wgsl")),
        );
        let curvature = self.kernel(&(flags.clone() + include_str!("../shaders/curvature.wgsl")));
        let correct = self.kernel(&(flags + include_str!("../shaders/correct.wgsl")));
        let forward = [&a, &b].map(|x| {
            self.bind(
                &residual,
                &[x, &vertices, &weights, &targets, &error, &deriv],
            )
        });
        let bend = self.bind(
            &curvature,
            &[&error, &deriv, &grad, &dims, &settings, &total],
        );
        let backward = [(&a, &b), (&b, &a)].map(|(x, y)| {
            self.bind(
                &correct,
                &[
                    x, &base, &starts, &links, &grad, y, &state, &dims, &settings, &total,
                ],
            )
        });
        let samples = (grid.indices.len() as u32).div_ceil(128);
        let nodes = (grid.base.len() as u32).div_ceil(128);
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            for k in 0..cfg.iterations {
                for (p, bindings, count) in [
                    (&residual, &forward[k % 2], samples),
                    (&curvature, &bend, samples),
                    (&correct, &backward[k % 2], nodes),
                ] {
                    pass.set_pipeline(p);
                    pass.set_bind_group(0, bindings, &[]);
                    pass.dispatch_workgroups(count, 1, 1);
                }
            }
        }
        self.queue.submit([enc.finish()]);
        self.read(if cfg.iterations.is_multiple_of(2) {
            &a
        } else {
            &b
        })
    }
}
