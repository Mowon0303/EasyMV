/// Second-order damped harmonic spring physics for silky, interruptible UI animations.
#[derive(Debug, Clone, Copy)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
    pub precision: f32,
}

impl SpringConfig {
    /// Weighty, fluid liquid-glass motion with virtually zero overshoot.
    pub const LIQUID: Self = Self {
        stiffness: 270.0,
        damping: 26.0,
        precision: 0.0008,
    };

    /// Crisp, immediate response for hover, press, and slider interaction.
    pub const SNAPPY: Self = Self {
        stiffness: 480.0,
        damping: 34.0,
        precision: 0.0008,
    };

    /// Subtle playful bounce for toasts, bubbles, and split morphing.
    pub const BOUNCY: Self = Self {
        stiffness: 340.0,
        damping: 21.0,
        precision: 0.0008,
    };

    /// Gentle glide for idle HUD fade-out and drop-zone glow.
    pub const SOFT: Self = Self {
        stiffness: 170.0,
        damping: 23.0,
        precision: 0.0008,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub config: SpringConfig,
}

impl Spring {
    pub fn new(initial: f32, config: SpringConfig) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            config,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= self.config.precision
            && self.velocity.abs() <= self.config.precision * 12.0
    }

    /// Advance spring by `dt` seconds using unconditionally stable sub-stepping.
    /// Returns `true` if still animating.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        let clamped_dt = dt.clamp(0.0, 0.05);
        const MAX_SUBSTEP: f32 = 0.004;
        let steps = ((clamped_dt / MAX_SUBSTEP).ceil() as u32).max(1);
        let h = clamped_dt / steps as f32;

        let k = self.config.stiffness;
        let c = self.config.damping;

        for _ in 0..steps {
            let x = self.value - self.target;
            let v = self.velocity;

            // Midpoint (RK2) integration for smooth, energy-accurate motion at any refresh rate.
            let a1 = -k * x - c * v;
            let x_mid = x + 0.5 * h * v;
            let v_mid = v + 0.5 * h * a1;
            let a2 = -k * x_mid - c * v_mid;

            self.value += h * v_mid;
            self.velocity += h * a2;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}
