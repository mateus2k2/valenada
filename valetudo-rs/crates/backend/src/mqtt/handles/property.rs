//! A Homie property: a value that can be read, set, or both. A property that
//! can only be set is a command.

use super::{HandleBase, MqttHandle};
use crate::mqtt::controller::Subscription;
use crate::mqtt::homie::{marshal, marshal_bool, unmarshal, DataType, HomieValue, Payload};
use crate::mqtt::{BoxFuture, MqttController};
use crate::{log_error, log_warn};
use serde_json::Value as Json;
use std::future::Future;
use std::sync::{Arc, Mutex, Weak};

/// Reads the value to publish.
pub type Getter =
    Box<dyn Fn(MqttController) -> BoxFuture<'static, Result<HomieValue, String>> + Send + Sync>;

/// Applies a received value: a string, a number (`null` for NaN) or a boolean,
/// depending on the property's data type.
pub type Setter =
    Box<dyn Fn(MqttController, Json) -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

/// Wraps an async closure as a [`Getter`].
pub fn getter<F, Fut>(f: F) -> Getter
where
    F: Fn(MqttController) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<HomieValue, String>> + Send + 'static,
{
    Box::new(move |controller| Box::pin(f(controller)))
}

/// Wraps an async closure as a [`Setter`].
pub fn setter<F, Fut>(f: F) -> Setter
where
    F: Fn(MqttController, Json) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), String>> + Send + 'static,
{
    Box::new(move |controller, value| Box::pin(f(controller, value)))
}

/// How a property can be used.
pub enum Access {
    Read(Getter),
    /// Settable only: a command.
    Command(Setter),
    ReadWrite(Getter, Setter),
}

pub struct PropertyOptions<'a> {
    pub parent_topic: &'a str,
    pub topic_name: &'a str,
    pub friendly_name: &'a str,
    pub datatype: DataType,
    /// `$format`: the allowed values of an enum, a range, or a hint.
    pub format: Option<String>,
    pub unit: Option<&'static str>,
    pub access: Access,
}

pub struct PropertyMqttHandle {
    base: HandleBase,
    datatype: DataType,
    format: Option<String>,
    unit: Option<&'static str>,
    getter: Option<Getter>,
    setter: Option<Setter>,
    /// What a command was last set to; published as its value.
    last_set_value: Mutex<Option<Json>>,
    me: Weak<Self>,
}

impl PropertyMqttHandle {
    pub fn new(options: PropertyOptions) -> Arc<Self> {
        let (getter, setter) = match options.access {
            Access::Read(getter) => (Some(getter), None),
            Access::Command(setter) => (None, Some(setter)),
            Access::ReadWrite(getter, setter) => (Some(getter), Some(setter)),
        };
        Arc::new_cyclic(|me| Self {
            base: HandleBase::new(
                options.parent_topic,
                options.topic_name,
                options.friendly_name,
            ),
            datatype: options.datatype,
            format: options.format,
            unit: options.unit,
            getter,
            setter,
            last_set_value: Mutex::new(None),
            me: me.clone(),
        })
    }

    pub fn base_topic(&self) -> &str {
        &self.base.base_topic
    }

    fn gettable(&self) -> bool {
        self.getter.is_some()
    }

    fn settable(&self) -> bool {
        self.setter.is_some()
    }

    /// Settable but not readable: published without retain, as what it was
    /// last set to.
    fn is_command(&self) -> bool {
        !self.gettable() && self.settable()
    }

    /// Handles a payload received on the `/set` topic.
    pub async fn set_homie(&self, controller: &MqttController, value: &str) -> Result<(), String> {
        let Some(setter) = &self.setter else {
            return Ok(());
        };
        let converted = match unmarshal(value, self.datatype, self.format.as_deref()) {
            Ok(converted) => converted,
            Err(e) => {
                log_warn!(
                    "Failed to parse received value, topic {}/set, value: '{value}': {e}",
                    self.base.base_topic
                );
                return Ok(());
            }
        };
        setter(controller.clone(), converted.clone()).await?;
        if self.gettable() {
            self.refresh(controller).await?;
        }
        if self.is_command() {
            *self.last_set_value.lock().unwrap() = Some(converted);
            self.refresh(controller).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl MqttHandle for PropertyMqttHandle {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn homie_attributes(&self) -> Vec<(&'static str, String)> {
        let mut attributes = vec![
            ("$name", self.base.friendly_name.clone()),
            ("$datatype", self.datatype.as_str().to_owned()),
            ("$settable", marshal_bool(self.settable()).to_owned()),
            ("$retained", marshal_bool(self.retained()).to_owned()),
        ];
        if let Some(unit) = self.unit {
            attributes.push(("$unit", unit.to_owned()));
        }
        if let Some(format) = &self.format {
            attributes.push(("$format", format.clone()));
        }
        attributes
    }

    fn retained(&self) -> bool {
        !self.is_command()
    }

    fn interesting_topics(&self) -> Vec<(String, Subscription)> {
        if !self.settable() {
            return Vec::new();
        }
        let me = self.me.clone();
        let handler: Subscription = Arc::new(move |controller, value| {
            let me = me.clone();
            Box::pin(async move {
                let Some(property) = me.upgrade() else {
                    return Ok(());
                };
                if let Err(e) = property.set_homie(&controller, &value).await {
                    log_error!(
                        "MQTT: Error while handling {}/set payload: {value} error: {e}",
                        property.base.base_topic
                    );
                }
                Ok(())
            })
        });
        vec![(format!("{}/set", self.base.base_topic), handler)]
    }

    async fn get_homie(&self, controller: &MqttController) -> Option<Payload> {
        let value = if self.is_command() {
            let last = self.last_set_value.lock().unwrap().clone()?;
            Ok(HomieValue::Json(last))
        } else {
            match &self.getter {
                Some(getter) => getter(controller.clone()).await,
                None => return None,
            }
        };
        match value.and_then(|v| marshal(v, self.datatype, self.format.as_deref())) {
            Ok(payload) => payload,
            Err(e) => {
                log_warn!(
                    "Failed to parse value to be sent for topic {}: {e}",
                    self.base.base_topic
                );
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::testing::{attributes, fixture};
    use serde_json::json;

    fn options<'a>(topic_name: &'a str, datatype: DataType, access: Access) -> PropertyOptions<'a> {
        PropertyOptions {
            parent_topic: "valetudo/robot/Node",
            topic_name,
            friendly_name: "Thing",
            datatype,
            format: None,
            unit: None,
            access,
        }
    }

    #[tokio::test]
    async fn attributes_describe_the_property() {
        let readable = PropertyMqttHandle::new(PropertyOptions {
            unit: Some("%"),
            format: Some("0:100".into()),
            ..options(
                "level",
                DataType::Integer,
                Access::Read(getter(|_| async { Ok(json!(41.6).into()) })),
            )
        });
        assert_eq!(readable.base_topic(), "valetudo/robot/Node/level");
        assert_eq!(
            attributes(&*readable).to_string(),
            r#"{"$name":"Thing","$datatype":"integer","$settable":"false","$retained":"true","$unit":"%","$format":"0:100"}"#
        );
        assert!(readable.interesting_topics().is_empty());
        let fx = fixture(false, &[]);
        assert_eq!(
            readable.get_homie(&fx.controller).await,
            Some(Payload::Text("42".into()))
        );

        let command = PropertyMqttHandle::new(PropertyOptions {
            format: Some("PERFORM".into()),
            ..options(
                "trigger",
                DataType::Enum,
                Access::Command(setter(|_, _| async { Ok(()) })),
            )
        });
        assert_eq!(
            attributes(&*command).to_string(),
            r#"{"$name":"Thing","$datatype":"enum","$settable":"true","$retained":"false","$format":"PERFORM"}"#
        );
        assert!(!command.retained());
        let topics = command.interesting_topics();
        assert_eq!(topics.len(), 1);
        assert_eq!(topics[0].0, "valetudo/robot/Node/trigger/set");
    }

    #[tokio::test]
    async fn a_command_publishes_what_it_was_last_set_to() {
        let fx = fixture(false, &[]);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let command = PropertyMqttHandle::new(PropertyOptions {
            format: Some("START,STOP".into()),
            ..options(
                "operation",
                DataType::Enum,
                Access::Command(setter(move |_, value| {
                    let log = log.clone();
                    async move {
                        if value == json!("STOP") {
                            return Err("cannot stop".to_string());
                        }
                        log.lock().unwrap().push(value);
                        Ok(())
                    }
                })),
            )
        });
        assert_eq!(command.get_homie(&fx.controller).await, None);
        // Not one of the enum's values: dropped with a warning.
        command.set_homie(&fx.controller, "start").await.unwrap();
        assert!(seen.lock().unwrap().is_empty());
        command.set_homie(&fx.controller, "START").await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![json!("START")]);
        assert_eq!(
            command.get_homie(&fx.controller).await,
            Some(Payload::Text("START".into()))
        );
        // A failing setter leaves the last value alone.
        assert!(command.set_homie(&fx.controller, "STOP").await.is_err());
        assert_eq!(
            command.get_homie(&fx.controller).await,
            Some(Payload::Text("START".into()))
        );
    }

    #[tokio::test]
    async fn a_value_that_does_not_fit_is_not_published() {
        let fx = fixture(false, &[]);
        let property = PropertyMqttHandle::new(PropertyOptions {
            format: Some("idle,error".into()),
            ..options(
                "status",
                DataType::Enum,
                Access::Read(getter(|_| async { Ok(json!(false).into()) })),
            )
        });
        assert_eq!(property.get_homie(&fx.controller).await, None);
        let failing = PropertyMqttHandle::new(options(
            "status",
            DataType::String,
            Access::Read(getter(|_| async { Err("no data".to_string()) })),
        ));
        assert_eq!(failing.get_homie(&fx.controller).await, None);
    }
}
