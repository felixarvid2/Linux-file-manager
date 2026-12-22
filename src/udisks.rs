//! USB sticks, memory cards and external disks through UDisks2: seeing
//! them, mounting, unlocking (LUKS), ejecting. Directly over D-Bus, so gvfs
//! is not needed.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use futures::StreamExt;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    pub object: String,
    pub drive: String,
    pub device: String,
    pub label: String,
    pub size: u64,
    pub mounted: Option<PathBuf>,
    /// Encrypted and not opened yet.
    pub locked: bool,
    pub ejectable: bool,
}

type Properties = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

const NAME: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";

fn get<T: TryFrom<OwnedValue>>(p: &Properties, key: &str) -> Option<T> {
    T::try_from(p.get(key)?.try_clone().ok()?).ok()
}

/// Paths are bytes with a zero at the end.
fn path(b: &[u8]) -> PathBuf {
    OsString::from_vec(b.iter().copied().take_while(|b| *b != 0).collect()).into()
}

pub async fn volumes(c: &Connection) -> zbus::Result<Vec<Volume>> {
    let p = Proxy::new(c, NAME, "/org/freedesktop/UDisks2", "org.freedesktop.DBus.ObjectManager").await?;
    let objects: Objects = p.call("GetManagedObjects", &()).await?;
    Ok(pick(&objects))
}

/// The ones that are not part of the system.
fn pick(objects: &Objects) -> Vec<Volume> {
    let mut out: Vec<Volume> = objects
        .iter()
        .filter_map(|(object, i)| {
            let block = i.get(BLOCK)?;
            if get::<bool>(block, "HintIgnore") == Some(true) {
                return None;
            }
            // What is inside an opened LUKS volume belongs to the same drive
            let backing: Option<OwnedObjectPath> = get(block, "CryptoBackingDevice");
            let outer = backing.and_then(|b| objects.get(&b)).and_then(|i| i.get(BLOCK));
            let drive: OwnedObjectPath = get(outer.unwrap_or(block), "Drive")?;
            let info = objects.get(&drive).and_then(|i| i.get(DRIVE));
            let yes = |k| info.is_some_and(|d| get::<bool>(d, k) == Some(true));
            let removable = yes("Removable") || yes("MediaRemovable") || yes("Ejectable")
                || info.and_then(|d| get::<String>(d, "ConnectionBus")).is_some_and(|b| b == "usb" || b == "sdio");
            let mounted = i
                .get(FILESYSTEM)
                .and_then(|f| get::<Vec<Vec<u8>>>(f, "MountPoints"))
                .and_then(|v| v.first().map(|b| path(b)));
            let locked = i.get(ENCRYPTED).is_some_and(|e| {
                get::<OwnedObjectPath>(e, "CleartextDevice").is_none_or(|p| p.as_str() == "/")
            });
            let internal = !removable && get::<bool>(block, "HintSystem") == Some(true);
            if internal || !(locked || i.contains_key(FILESYSTEM)) {
                return None;
            }
            let device = get::<Vec<u8>>(block, "PreferredDevice").map(|b| path(&b)).unwrap_or_default();
            let name = info.map(|d| {
                let part = |k| get::<String>(d, k).unwrap_or_default();
                format!("{} {}", part("Vendor"), part("Model")).trim().to_string()
            });
            let label = get::<String>(block, "IdLabel")
                .filter(|s| !s.is_empty())
                .or(name.filter(|s| !s.is_empty()))
                .unwrap_or_else(|| device.to_string_lossy().into_owned());
            Some(Volume {
                object: object.to_string(),
                drive: drive.to_string(),
                device: device.to_string_lossy().into_owned(),
                label,
                size: get(block, "Size").unwrap_or(0),
                mounted,
                locked,
                ejectable: removable,
            })
        })
        .collect();
    out.sort_by(|a, b| a.device.cmp(&b.device));
    out
}

fn options() -> HashMap<&'static str, Value<'static>> {
    HashMap::new()
}

fn message(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(text), _) => text.clone(),
        e => e.to_string(),
    }
}

/// Mounts, and says where.
pub async fn mount(object: String) -> Result<PathBuf, String> {
    let go = async {
        let c = Connection::system().await?;
        let p = Proxy::new(&c, NAME, object, FILESYSTEM).await?;
        p.call::<_, _, String>("Mount", &(options(),)).await
    };
    go.await.map(PathBuf::from).map_err(|e: zbus::Error| message(&e))
}

/// Opens an encrypted volume and mounts what is in it.
pub async fn unlock(object: String, passphrase: String) -> Result<PathBuf, String> {
    let go = async {
        let c = Connection::system().await?;
        let p = Proxy::new(&c, NAME, object, ENCRYPTED).await?;
        p.call::<_, _, OwnedObjectPath>("Unlock", &(passphrase, options())).await
    };
    let inner = go.await.map_err(|e: zbus::Error| message(&e))?;
    mount(inner.to_string()).await
}

/// Unmounts everything on the drive, locks it, and ejects or powers it off,
/// so that it can be taken out.
pub async fn eject(volume: Volume) -> Result<(), String> {
    let go = async {
        let c = Connection::system().await?;
        let all = volumes(&c).await?;
        for v in all.iter().filter(|v| v.drive == volume.drive && v.mounted.is_some()) {
            Proxy::new(&c, NAME, v.object.clone(), FILESYSTEM)
                .await?
                .call::<_, _, ()>("Unmount", &(options(),))
                .await?;
        }
        let p = Proxy::new(&c, NAME, "/org/freedesktop/UDisks2", "org.freedesktop.DBus.ObjectManager").await?;
        let objects: Objects = p.call("GetManagedObjects", &()).await?;
        for (object, i) in &objects {
            let ours = i.get(BLOCK).and_then(|b| get::<OwnedObjectPath>(b, "Drive")).is_some_and(|d| d.as_str() == volume.drive);
            let open = i.get(ENCRYPTED).and_then(|e| get::<OwnedObjectPath>(e, "CleartextDevice")).is_some_and(|p| p.as_str() != "/");
            if ours && open {
                Proxy::new(&c, NAME, object.clone(), ENCRYPTED).await?.call::<_, _, ()>("Lock", &(options(),)).await?;
            }
        }
        // It is safe to take out now; the rest only makes the light go off,
        // and not every drive can do it
        let d = Proxy::new(&c, NAME, volume.drive, DRIVE).await?;
        if d.call::<_, _, ()>("PowerOff", &(options(),)).await.is_err() {
            let _ = d.call::<_, _, ()>("Eject", &(options(),)).await;
        }
        Ok(())
    };
    go.await.map_err(|e: zbus::Error| message(&e))
}

/// The volumes now, and again every time something changes. Ends at once
/// where UDisks is not installed.
pub fn watch() -> impl futures::Stream<Item = Vec<Volume>> {
    futures::stream::unfold(None::<(Connection, MessageStream)>, |state| async move {
        let (c, mut changes) = match state {
            None => {
                let c = Connection::system().await.ok()?;
                let rule = MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .sender(NAME)
                    .ok()?
                    .build();
                let changes = MessageStream::for_match_rule(rule, &c, None).await.ok()?;
                (c, changes)
            }
            Some((c, mut changes)) => {
                let _ = changes.next().await?;
                (c, changes)
            }
        };
        // One plug gives many signals: wait until they have stopped
        while let Ok(Some(_)) = tokio::time::timeout(std::time::Duration::from_millis(250), changes.next()).await {}
        let v = volumes(&c).await.ok()?;
        Some((v, Some((c, changes))))
    })
}
