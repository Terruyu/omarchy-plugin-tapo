use serde_json::Value;
use std::time::Duration;
use tapo::{
    ApiClient, ColorLightHandler, DeviceType, LightHandler, PlugEnergyMonitoringHandler,
    PlugHandler,
};

use crate::config::DeviceEntry;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelClass {
    Plug,
    PlugEnergy,
    WhiteLight,
    ColorLight,
}

impl ModelClass {
    pub fn kind(&self) -> &'static str {
        match self {
            ModelClass::Plug | ModelClass::PlugEnergy => "plug",
            ModelClass::WhiteLight | ModelClass::ColorLight => "light",
        }
    }

    pub fn supports_brightness(&self) -> bool {
        matches!(self, ModelClass::WhiteLight | ModelClass::ColorLight)
    }

}

pub fn classify(model: &str) -> Option<ModelClass> {
    match DeviceType::from_model(model.trim()) {
        DeviceType::Plug | DeviceType::PowerStrip | DeviceType::PowerStripEnergyMonitoring => {
            Some(ModelClass::Plug)
        }
        DeviceType::PlugEnergyMonitoring => Some(ModelClass::PlugEnergy),
        DeviceType::Light => Some(ModelClass::WhiteLight),
        DeviceType::ColorLight => Some(ModelClass::ColorLight),
        _ => None,
    }
}

pub enum Control {
    Plug(PlugHandler),
    PlugEnergy(PlugEnergyMonitoringHandler),
    White(LightHandler),
    Color(ColorLightHandler),
}

fn err(e: tapo::Error) -> String {
    format!("{e}")
}

pub async fn connect(email: &str, password: &str, entry: &DeviceEntry) -> Result<Control, String> {
    let client = ApiClient::new(email.to_string(), password.to_string())
        .with_timeout(Duration::from_secs(8));
    let ip = entry.ip.clone();
    let model = entry.model.trim().to_ascii_uppercase();
    let control = if model.starts_with("P110") || model.starts_with("P115") {
        Control::PlugEnergy(client.p110(ip).await.map_err(err)?)
    } else if model.starts_with("P125") {
        Control::Plug(client.p125(ip).await.map_err(err)?)
    } else if model.starts_with("TP10") {
        Control::Plug(client.tp10(ip).await.map_err(err)?)
    } else if classify(&entry.model) == Some(ModelClass::Plug) {
        Control::Plug(client.p100(ip).await.map_err(err)?)
    } else if model.starts_with("L510") {
        Control::White(client.l510(ip).await.map_err(err)?)
    } else if model.starts_with("L520") {
        Control::White(client.l520(ip).await.map_err(err)?)
    } else if model.starts_with("L610") {
        Control::White(client.l610(ip).await.map_err(err)?)
    } else if model.starts_with("L430") {
        Control::Color(client.l430(ip).await.map_err(err)?)
    } else if model.starts_with("L535") {
        Control::Color(client.l535(ip).await.map_err(err)?)
    } else if model.starts_with("L630") {
        Control::Color(client.l630(ip).await.map_err(err)?)
    } else if classify(&entry.model) == Some(ModelClass::ColorLight) {
        Control::Color(client.l530(ip).await.map_err(err)?)
    } else {
        return Err(format!(
            "model {} is not supported yet (plugs P100/P105/P110/P115/P125/TP10, bulbs L430/L510/L520/L530/L531/L535/L610/L630)",
            entry.model
        ));
    };
    Ok(control)
}

impl Control {
    pub async fn set_power(&self, on: bool) -> Result<(), String> {
        match self {
            Control::Plug(h) => if on { h.on().await } else { h.off().await },
            Control::PlugEnergy(h) => if on { h.on().await } else { h.off().await },
            Control::White(h) => if on { h.on().await } else { h.off().await },
            Control::Color(h) => if on { h.on().await } else { h.off().await },
        }
        .map_err(err)
    }

    pub async fn set_brightness(&self, value: u8) -> Result<(), String> {
        match self {
            Control::White(h) => h.set_brightness(value).await.map_err(err),
            Control::Color(h) => h.set_brightness(value).await.map_err(err),
            _ => Err("this device has no brightness".to_string()),
        }
    }

    pub async fn set_hsv(&self, hue: u16, saturation: u8) -> Result<(), String> {
        match self {
            Control::Color(h) => h.set_hue_saturation(hue, saturation).await.map_err(err),
            _ => Err("this device has no colour".to_string()),
        }
    }

    pub async fn set_temp(&self, kelvin: u16) -> Result<(), String> {
        match self {
            Control::Color(h) => h.set_color_temperature(kelvin).await.map_err(err),
            _ => Err("this device has no white temperature".to_string()),
        }
    }

    pub async fn info_json(&self) -> Result<Value, String> {
        match self {
            Control::Plug(h) => h.get_device_info_json().await,
            Control::PlugEnergy(h) => h.get_device_info_json().await,
            Control::White(h) => h.get_device_info_json().await,
            Control::Color(h) => h.get_device_info_json().await,
        }
        .map_err(err)
    }
}
