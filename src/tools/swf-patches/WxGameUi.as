package aola.tools {
    import flash.external.ExternalInterface;
    import flash.system.ApplicationDomain;
    import flash.display.DisplayObject;
    import flash.display.DisplayObjectContainer;
    import flash.utils.clearTimeout;
    import flash.utils.getQualifiedClassName;
    import flash.utils.getTimer;
    import flash.utils.setTimeout;

    public final class WxGameUi {
        private static var controlDomain:ApplicationDomain;
        public static function bindControl(domain:ApplicationDomain):void {
            controlDomain=domain;
            ensurePassiveLineup();
        }
        public static function install():void {
            try {
                if (!ExternalInterface.available) return;
                ExternalInterface.addCallback("onAolaOpenPanel", openPanel);
                ExternalInterface.addCallback("onAolaClearOverlays", clearOverlays);
                ExternalInterface.addCallback("onAolaNavigate", navigate);
                ExternalInterface.addCallback("onAolaThemeApply", applyTheme);
                ExternalInterface.addCallback("onAolaThemeRead", readTheme);
                ExternalInterface.addCallback("onAolaWorkshopReady", workshopReady);
                ExternalInterface.addCallback("onAolaWorkshopSend", sendWorkshopMessage);
                ExternalInterface.addCallback("onAolaLineupRead", readLineupState);
                ExternalInterface.addCallback("onAolaLineupCapture", captureLineup);
                ExternalInterface.addCallback("onAolaLineupRestore", restoreLineup);
            } catch (ignored:Error) {}
        }

        private static function definition(name:String):Object {
            var domain:ApplicationDomain = ApplicationDomain.currentDomain;
            if (controlDomain && controlDomain.hasDefinition(name)) return controlDomain.getDefinition(name);
            return domain.hasDefinition(name) ? domain.getDefinition(name) : null;
        }

        private static function workshopSocket():Object {
            try {
                var cls:Object = definition("mmo.framework.comm.SocketClient");
                var socket:Object = cls ? cls.instance : null;
                if (socket && socket.sendXtMsg is Function) return socket;
            } catch (ignored:Error) {}
            return null;
        }

        private static function workshopReady():Boolean {
            try {
                var socket:Object = workshopSocket();
                return socket != null && socket.isConnected === true;
            } catch (ignored:Error) { return false; }
        }

        private static function sendWorkshopMessage(rawJson:String):String {
            const invalid:String = '{"ok":false,"reason":"InvalidPayload"}';
            var packet:Object;
            try { packet = JSON.parse(rawJson); }
            catch (ignored:Error) { return invalid; }
            if (!packet || packet is Array || typeof packet != "object" ||
                typeof packet.id != "number" || packet.id < 0 || packet.id > 65535 || packet.id != uint(packet.id) ||
                typeof packet.cmd != "string" || !packet.cmd.length || packet.cmd.length > 256 || /^\s|\s$/.test(packet.cmd) ||
                typeof packet.param != "object" || packet.param is Array) return invalid;

            var socket:Object = workshopSocket();
            if (!socket) return '{"ok":false,"reason":"SocketUnavailable"}';
            var param:Object = packet.param === null ? {} : packet.param;
            delete param[":ext_seq;"];
            try {
                if (socket.isConnected !== true) return '{"ok":false,"reason":"NotConnected"}';
                // The public numeric-extension API assigns the normal connection's sequence.
                socket.sendXtMsg(int(packet.id), packet.cmd, param);
                return '{"ok":true}';
            } catch (error:Error) { return '{"ok":false,"reason":"SendFailed"}'; }
        }

        private static function clearOverlays():Boolean {
            var handled:Boolean = false;
            // ProgressFullSprite removes only its own dialogs. Keep confirmations intact.
            try {
                var progress:Object = definition("mmo.common.ProgressFullSprite");
                if (progress) {
                    progress.close();
                    progress.unlockScreen();
                    handled = true;
                }
            } catch (ignored:Error) {}
            try {
                var layers:Object = definition("mmo.loader.layer.LayerManager");
                if (!layers) return handled;
                var fight:DisplayObjectContainer = layers.getFightingTips() as DisplayObjectContainer;
                for each (var layer:DisplayObjectContainer in [fight, layers.getBaseTips()]) {
                    if (!layer) continue;
                    for (var i:int = layer.numChildren - 1; i >= 0; i--) layer.removeChildAt(i);
                    handled = true;
                }
                // PetHolder attaches its popup to a sibling container outside the tips layer.
                if (fight && fight.stage) {
                    var todo:Array = [fight.stage];
                    while (todo.length) {
                        var parent:DisplayObjectContainer = todo.pop();
                        for (i = parent.numChildren - 1; i >= 0; i--) {
                            var child:DisplayObject = parent.getChildAt(i);
                            if (getQualifiedClassName(child) == "mmo.petfightnew.common.panel::PetSkillTips")
                                parent.removeChildAt(i);
                            else if (child is DisplayObjectContainer) todo.push(child);
                        }
                    }
                }
            } catch (ignored:Error) {}
            return handled;
        }

        private static function navigate(key:String, file:String, cls:String, data:String):String {
            try {
                var services:Object = definition("mmo.interfaces.ServiceContainer");
                var fightClass:Object = definition("mmo.interfaces.pet.fight.IPetFight");
                if (!services || !fightClass) return "unavailable";
                var fight:Object = services.getService(fightClass);
                if (!fight) return "unavailable";
                if (fight.isFighting()) return "blocked";
                if (key) {
                    var scenes:Object = definition("mmo.play.scene.SceneManager");
                    if (!scenes) return "unavailable";
                    scenes.getInstance().loadScene(key);
                } else {
                    var helper:Object = definition("mmo.play.activity.helper.Panel_Helper");
                    if (!helper || !file || !cls) return "unavailable";
                    var params:Object = null;
                    if (data) {
                        params = {};
                        var fields:Array = data.split("_");
                        for (var i:int=0; i+1<fields.length; i+=2) params[fields[i]]=fields[i+1];
                    }
                    helper.loadResAndShow(file, cls, params);
                }
                return "requested";
            } catch (error:Error) { return "failed"; }
        }

        private static function openPanel(id:String):String {
            var resource:String;
            var cls:String;
            switch (id) {
                case "theme-settings":
                    resource = "activityres/activity240927/controlbarskinsetting/controlbarskinsetting_code";
                    cls = "mmo.activity240927.controlbarskinsetting.panel.CBSS_MainPl";
                    break;
                case "summoner":
                    resource = "activityres/activity250516/newzhaohuanshi/newzhaohuanshi_code";
                    cls = "mmo.activity250516.newzhaohuanshi.panel.NZHS_MainPl";
                    break;
                default:
                    return "blocked";
            }
            try {
                var helper:Object = definition("mmo.play.activity.helper.Panel_Helper");
                var services:Object = definition("mmo.interfaces.ServiceContainer");
                var fightClass:Object = definition("mmo.interfaces.pet.fight.IPetFight");
                if (!helper || !services || !fightClass) return "unavailable";
                var fight:Object = services.getService(fightClass);
                if (!fight) return "unavailable";
                if (fight.isFighting()) return "blocked";
                helper.loadResAndShow(resource,cls);
                return "requested";
            } catch (error:Error) { return "failed"; }
        }

        private static function applyTheme(id:int, request:int):String {
            var status:String = "NotReady";
            var reason:String = "";
            if (id < 0 || id > 10 || request < 1) status = "Failed";
            else {
                try {
                    var handler:Object = definition("mmo.controlv2.controlbarskin.ControlBarSkinHandler");
                    if (handler && handler["applyTheme"] is Function) return handler.applyTheme(id, request);
                } catch (error:Error) { status = "Failed"; reason = error.message; }
            }
            return JSON.stringify({themeId:id,requestId:request,status:status,message:reason});
        }

        private static function readTheme():int {
            try {
                var handler:Object = definition("mmo.controlv2.controlbarskin.ControlBarSkinHandler");
                var services:Object = definition("mmo.interfaces.ServiceContainer");
                var controlClass:Object = definition("mmo.interfaces.control.IControlService");
                if (!handler || !(handler["applyTheme"] is Function) || !services || !controlClass) return -1;
                var control:Object = services.getService(controlClass);
                var node:DisplayObject = control ? control.commonMapButton as DisplayObject : null;
                if (!node || !node.stage) return -1;
                while (node) {
                    var name:String = getQualifiedClassName(node);
                    for (var id:int=1; id<=10; id++) {
                        if (name == "aola.theme.t"+id+".mmo.controlv2.controlbarskin.skin::Skin"+id) return id;
                    }
                    node = node.parent;
                }
                return 0;
            } catch (ignored:Error) {}
            return -1;
        }

        // Always-on single-account lineup controller (works without opening the backpack UI).
        private static var lineupBag:Object;
        private static var lineupSlot:Object;
        private static var lineupPlan:Object;
        private static var lineupSection:String;
        private static var lineupStage:String = "ready";
        private static var lineupMessage:String = "";
        private static var lineupSerial:uint;
        private static var lineupTimer:uint;
        private static var lineupListener:Function;
        private static var lineupEventName:String;
        private static var lineupEmitter:Object;
        private static var lineupCaptureId:String = "";
        private static var lineupCaptured:Object;
        private static var lineupSteps:int;
        private static var passiveSocket:Object;
        private static var lastAutoFetchMs:int = -10000;

        private static function petClientType():Object { return definition("mmo.framework.comm.PetClient"); }
        private static function petClient():Object {
            var cls:Object = petClientType();
            return cls ? cls.instance : null;
        }
        private static function lineupSocket():Object {
            var cls:Object = definition("mmo.framework.comm.SocketClient");
            return cls ? cls.instance : null;
        }
        private static function lineupMaterials(kind:String):Object {
            return definition("mmo.framework.comm.material." +
                (kind == "cards" ? "HKClient" : kind == "artifacts" ? "ToteClient" : "CrystalKeyClient"));
        }
        private static function lineupFighting():Boolean {
            try {
                var services:Object = definition("mmo.interfaces.ServiceContainer");
                var fightClass:Object = definition("mmo.interfaces.pet.fight.IPetFight");
                if (services && fightClass) {
                    var fight:Object = services.getService(fightClass);
                    if (fight && fight.isFighting()) return true;
                }
            } catch (ignored:Error) {}
            return false;
        }
        private static function lineupPermitted():Boolean {
            var socket:Object = lineupSocket();
            var pet:Object = petClient();
            if (!socket || socket.isConnected !== true || !pet || !(pet.viewAllPM is Function)) return false;
            if (lineupFighting()) return false;
            try {
                return ExternalInterface.call("aolaLineupEditingAllowed") === true;
            } catch (ignored:Error) { return false; }
        }
        private static function lineupAvailable():Array {
            var result:Array = [];
            try {
                var pet:Object = petClient();
                if (pet && pet.setPmBattleList is Function && pet.viewAllPM is Function) result.push("order");
            } catch (ignored:Error) {}
            try {
                var cards:Object = lineupMaterials("cards");
                if (cards && cards.getMyHKData is Function && cards.saveCard is Function) result.push("cards");
            } catch (ignored2:Error) {}
            try {
                var arts:Object = lineupMaterials("artifacts");
                if (arts && arts.getMyData is Function && arts.putOn is Function) result.push("artifacts");
            } catch (ignored3:Error) {}
            try {
                var keys:Object = lineupMaterials("keys");
                if (keys && keys.getBindData is Function && keys.equipBindKey is Function) result.push("keys");
            } catch (ignored4:Error) {}
            return result;
        }
        private static function ensurePassiveLineup():void {
            try {
                var socket:Object = lineupSocket();
                var cls:Object = petClientType();
                if (!socket || !cls || !(socket.addEventListener is Function)) return;
                if (passiveSocket === socket) return;
                if (passiveSocket && passiveSocket.removeEventListener is Function) {
                    try { passiveSocket.removeEventListener(String(cls.RSPN_VIEW_ALL_PM), onPassiveBag); } catch (e1:Error) {}
                    try { passiveSocket.removeEventListener("2216", onPassiveBag); } catch (e2:Error) {}
                }
                passiveSocket = socket;
                socket.addEventListener(String(cls.RSPN_VIEW_ALL_PM), onPassiveBag);
                socket.addEventListener("2216", onPassiveBag);
            } catch (ignored:Error) {}
        }
        private static function onPassiveBag(e:Object):void {
            try {
                if (!e || !e.params) return;
                applyBagReply(e.params);
            } catch (ignored:Error) {}
        }
        private static function lineupId(value:*, min:int=0):Number {
            var n:Number = Number(value);
            if (value == null || String(value).length == 0 || n < min || n > 4294967295 || n != Math.floor(n) || !isFinite(n))
                throw new Error("背包资料含无效编号");
            return n;
        }
        private static function lineupConfigList(value:String, separator:String, count:int, kind:String):Array {
            var out:Array = [];
            var fields:Array = value.split(separator);
            if (fields.length != count) throw new Error("背包配置槽数不完整");
            for each (var field:String in fields) {
                var parts:Array;
                if (kind == "cards") {
                    parts = field.split(":");
                    if (parts.length != 2) throw new Error("魂卡资料不完整");
                    out.push(lineupId(parts[1]));
                } else if (kind == "artifacts") {
                    if (!field) out.push(null);
                    else {
                        parts = field.split(";");
                        if (parts.length < 3) throw new Error("魂器资料不完整");
                        out.push({instanceId:lineupId(parts[0],1),configId:lineupId(parts[1],1)});
                    }
                } else out.push(lineupId(field));
            }
            return out;
        }
        private static function parseLineupBag(rows:Array):Object {
            if (!rows || !rows.length || rows.length > 6) throw new Error("等待完整的 1 至 6 只亚比背包");
            var owner:Number = 0, pets:Array = [], seen:Object = {};
            for each (var row:Object in rows) {
                var v:Object = row.pmPView || row.pmSView;
                var uid:Number = lineupId(v.m,1), petId:Number = lineupId(v.i,1);
                if ((owner && owner != uid) || seen[petId]) throw new Error("背包所属角色或实例不一致");
                owner = uid; seen[petId] = true;
                if (!(v.pcp is String)) throw new Error("背包缺少配置资料");
                var xml:XML = new XML(v.pcp);
                if (xml.localName() != "p") throw new Error("背包配置格式无效");
                pets.push({petId:petId,raceId:lineupId(v.r,1),name:String(v.nm||""),
                    soulCards:xml.@soc.length()?lineupConfigList(String(xml.@soc),"#",5,"cards"):null,
                    soulArtifacts:xml.@tt.length()?lineupConfigList(String(xml.@tt),"|",2,"artifacts"):null,
                    crystalKeys:xml.@ctk.length()?lineupConfigList(String(xml.@ctk),"_",2,"keys"):null});
            }
            return {ownerPlayerId:owner,pets:pets};
        }
        private static function applyBagReply(data:Object):void {
            if (!data || !(data.pmList is Array) || data.pms == null) return;
            var ordered:Array = [], indexed:Object = {};
            for each (var row:Object in data.pmList) {
                var v:Object = row.pmPView || row.pmSView;
                indexed[lineupId(v.i,1)] = row;
            }
            for each (var key:String in String(data.pms||"").split("#")) {
                if (!key || key == "0") continue;
                if (!indexed[key]) throw new Error("背包排序与服务器的实例资料不符");
                ordered.push(indexed[key]);
            }
            if (ordered.length != data.pmList.length) throw new Error("背包排序与服务器的实例资料不符");
            lineupBag = parseLineupBag(ordered);
            if (data.cui != null && data.prv is Array) {
                var cui:int = int(data.cui);
                var matched:Object = null;
                for each (var preset:Object in data.prv) {
                    if (preset && int(preset.i) == cui) {
                        matched = {id:cui, slot:int(preset.useUp), name:String(preset.n || "")};
                        break;
                    }
                }
                if (matched) lineupSlot = matched;
            }
        }
        private static function lineupOrder(pets:Array):String {
            var ids:Array = [];
            for each (var pet:Object in pets) ids.push(pet.petId);
            return ids.join("#");
        }
        private static function normalizeLineupOrder(pms:String):String {
            var ids:Array = [];
            for each (var key:String in String(pms||"").split("#")) {
                if (key && key != "0") ids.push(key);
            }
            return ids.join("#");
        }
        private static function lineupLookup(petId:Number):Object {
            if (!lineupBag || !(lineupBag.pets is Array)) return null;
            for each (var pet:Object in lineupBag.pets) if (pet.petId == petId) return pet;
            return null;
        }
        private static function lineupDisarm():void {
            ++lineupSerial;
            if (lineupTimer) clearTimeout(lineupTimer);
            lineupTimer = 0;
            if (lineupListener && lineupEmitter && lineupEmitter.removeEventListener is Function) {
                lineupEmitter.removeEventListener(lineupEventName, lineupListener);
            }
            lineupListener = null; lineupEmitter = null;
        }
        private static function lineupFinish(next:String, text:String):void {
            lineupDisarm(); lineupPlan = null; lineupStage = next; lineupMessage = text;
        }
        private static function lineupGuarded(next:Function):Function {
            lineupDisarm();
            var token:uint = lineupSerial;
            lineupTimer = setTimeout(function():void {
                if (token == lineupSerial) lineupFinish("failed", "游戏回读超时，请点「重新读取」核对后再试");
            }, 10000);
            return function(data:Object):void {
                if (lineupSerial != token || !lineupPlan) return;
                lineupDisarm();
                try {
                    if (!lineupPermitted()) throw new Error("当前已进入战斗或连接断开");
                    if (lineupBag && lineupPlan.ownerPlayerId && lineupBag.ownerPlayerId != lineupPlan.ownerPlayerId)
                        throw new Error("当前角色已变更");
                    next(data);
                } catch (e:Error) { lineupFinish("failed", e.message); }
            };
        }
        private static function lineupListen(eventKey:String, next:Function, predicate:Function=null):void {
            var callback:Function = lineupGuarded(next);
            var type:Object = petClientType();
            lineupEmitter = lineupSocket();
            lineupEventName = String(type[eventKey]);
            lineupListener = function(e:Object):void {
                var data:Object = e.params;
                if (!predicate || predicate(data)) callback(data);
            };
            lineupEmitter.addEventListener(lineupEventName, lineupListener);
        }
        private static function lineupRefresh(next:Function):void {
            lineupListen("RSPN_VIEW_ALL_PM", function(data:Object):void {
                applyBagReply(data);
                if (!lineupBag) throw new Error("未收到有效背包资料");
                if (lineupPlan && lineupPlan.ownerPlayerId && lineupBag.ownerPlayerId != lineupPlan.ownerPlayerId)
                    throw new Error("方案所属角色与当前账号不符");
                next();
            });
            petClient().viewAllPM();
        }
        private static function readLineupState(token:String=null):String {
            ensurePassiveLineup();
            var sock:Object = lineupSocket();
            if (!sock || sock.isConnected !== true) {
                if (lineupPlan) lineupFinish("failed", "游戏连接已断开");
                lineupBag = null; lineupSlot = null;
            }
            var canEdit:Boolean = lineupPermitted();
            if (canEdit && !lineupBag && !lineupPlan) {
                var now:int = getTimer();
                if (now - lastAutoFetchMs >= 4000) {
                    lastAutoFetchMs = now;
                    try { petClient().viewAllPM(); } catch (ignored:Error) {}
                }
            }
            var ready:Boolean = canEdit && lineupBag != null;
            var msg:String = lineupMessage;
            if (!canEdit) msg = lineupFighting() ? "战斗中暂不可更换阵容" : "请先登录游戏并进入场景";
            else if (!lineupBag && !msg) msg = "正在读取当前默认背包…";
            var result:Object = {
                current: lineupBag,
                activeSlot: lineupSlot,
                stage: ready ? lineupStage : (canEdit ? "loading" : "unavailable"),
                message: msg,
                captureId: lineupCaptureId,
                sections: ready ? lineupAvailable() : [],
                canSave: ready && !lineupPlan
            };
            if (token && token == lineupCaptureId && ready && lineupStage == "ready") result.captured = lineupCaptured;
            return JSON.stringify(result);
        }
        private static function captureLineup(token:String):String {
            ensurePassiveLineup();
            if (lineupPlan || !lineupPermitted()) return readLineupState();
            lineupCaptureId = token; lineupCaptured = null;
            lineupPlan = {ownerPlayerId: lineupBag ? lineupBag.ownerPlayerId : 0};
            lineupStage = "saving"; lineupMessage = "正在核对两次背包读数";
            try {
                lineupRefresh(function():void {
                    lineupPlan.ownerPlayerId = lineupBag.ownerPlayerId;
                    var frozen:String = JSON.stringify(lineupBag);
                    lineupRefresh(function():void {
                        if (JSON.stringify(lineupBag) != frozen) throw new Error("两次回读之间背包发生变化");
                        lineupCaptured = lineupBag;
                        lineupFinish("ready", "两次服务器背包回读一致");
                    });
                });
            } catch (e:Error) { lineupFinish("failed", e.message); }
            return readLineupState();
        }
        private static function restoreLineup(raw:String, part:String):String {
            ensurePassiveLineup();
            if (lineupPlan) return readLineupState();
            try {
                if (!lineupPermitted() || !lineupBag || lineupAvailable().indexOf(part) < 0)
                    throw new Error("请先在战外等待背包资料就绪");
                var preset:Object = JSON.parse(raw);
                if (preset.ownerPlayerId != lineupBag.ownerPlayerId || !(preset.pets is Array) || !preset.pets.length || preset.pets.length > 6)
                    throw new Error("方案所属角色或名单无效");
                lineupCaptured = null; lineupCaptureId = ""; lineupSteps = 0;
                lineupPlan = preset; lineupSection = part; lineupStage = "restoring";
                lineupMessage = "正在核对当前默认背包";
                lineupRefresh(function():void {
                    if (lineupSection == "order") restoreLineupOrder();
                    else advanceLineup();
                });
            } catch (e:Error) { lineupFinish("failed", e.message); }
            return readLineupState();
        }
        private static function restoreLineupOrder():void {
            var desired:String = lineupOrder(lineupPlan.pets);
            var verifyMatch:Function = function():Boolean {
                if (!lineupBag || lineupOrder(lineupBag.pets) != desired) return false;
                for (var i:int = 0; i < lineupPlan.pets.length; i++) {
                    if (lineupBag.pets[i].raceId != lineupPlan.pets[i].raceId) return false;
                }
                return true;
            };
            if (verifyMatch()) { lineupFinish("ready", "服务器回读确认当前默认背包顺序一致"); return; }
            lineupMessage = "正在切换当前默认背包阵容并等待服务器回读";
            lineupListen("RSPN_SET_PM_BATTLE_LIST", function(data:Object):void {
                if (normalizeLineupOrder(data.pms) != desired) throw new Error("服务器返回的顺序与方案不同");
                lineupRefresh(function():void {
                    if (!verifyMatch()) throw new Error("背包回读顺序或亚比品种与方案不同");
                    lineupFinish("ready", "服务器回读确认当前默认背包顺序一致");
                });
            });
            petClient().setPmBattleList(desired);
        }
        private static function lineupField():String {
            return lineupSection == "cards" ? "soulCards" : lineupSection == "artifacts" ? "soulArtifacts" : "crystalKeys";
        }
        private static function lineupEqual(a:*, b:*):Boolean {
            return lineupSection == "artifacts" ? !a || (b && a.instanceId == b.instanceId && a.configId == b.configId) : a == b;
        }
        private static function advanceLineup():void {
            var hadField:Boolean = false;
            for each (var wanted:Object in lineupPlan.pets) {
                var here:Object = lineupLookup(wanted.petId), key:String = lineupField();
                if (!here) throw new Error("请先恢复背包顺序，再恢复配置");
                if (here.raceId != wanted.raceId) throw new Error("恢复期间背包发生变化");
                var goal:Array = wanted[key];
                if (!goal) continue;
                hadField = true;
                var actual:Array = here[key];
                if (!actual || actual.length != goal.length) throw new Error("该亚比缺少相应配置资料");
                for (var slot:int = 0; slot < goal.length; slot++) {
                    if (lineupEqual(goal[slot], actual[slot])) continue;
                    if (++lineupSteps > 30) throw new Error("配置持续变化，请重新读取背包");
                    changeLineupSlot(wanted, here, slot); return;
                }
            }
            lineupFinish("ready", hadField ? "整套阵容的所选配置已通过服务器回读" : "该方案没有此项配置");
        }
        private static function changeLineupSlot(wanted:Object, here:Object, slot:int):void {
            var petId:int = wanted.petId, key:String = lineupField(), goal:Array = wanted[key];
            lineupMessage = "正在恢复 " + (wanted.name || petId) + "，等待服务器确认";
            var accepted:Function = function(reply:Object):void {
                if (!reply || reply.r != 1) throw new Error("游戏未确认本次配置修改，请核对已完成的项目");
                lineupRefresh(function():void {
                    var pet:Object = lineupLookup(petId);
                    if (!pet || !pet[key] || !lineupEqual(goal[slot], pet[key][slot]))
                        throw new Error("配置修改后的背包回读不一致");
                    advanceLineup();
                });
            };
            var api:Object = lineupMaterials(lineupSection);
            var stillCurrent:Function = function():void {
                var recent:Object = lineupLookup(petId);
                if (!recent || recent.raceId != wanted.raceId || JSON.stringify(recent[key]) != JSON.stringify(here[key]))
                    throw new Error("等待游戏确认期间该亚比配置发生变化");
            };
            if (lineupSection == "keys") {
                if (!goal[slot]) throw new Error("游戏未提供已核实的单槽晶钥卸下操作");
                api.getBindData(petId, lineupGuarded(function(data:Object):void {
                    if (!data || data.r != 1 || !(data.ids is Array) || data.ids.indexOf(goal[slot]) < 0)
                        throw new Error("目标晶钥尚未绑定到该亚比");
                    stillCurrent();
                    api.equipBindKey(petId, slot, goal[slot], lineupGuarded(accepted));
                }));
            } else if (lineupSection == "artifacts") {
                api.getMyData(lineupGuarded(function(data:Object):void {
                    var item:Object = goal[slot];
                    if (data && data.utl is Array) for each (var entry:Object in data.utl) {
                        if (entry.ui == item.instanceId && entry.ti == item.configId) {
                            stillCurrent();
                            api.putOn(petId, item.instanceId, lineupGuarded(accepted)); return;
                        }
                    }
                    throw new Error("在自己的魂器库存中未找到目标实例");
                }));
            } else {
                api.getMyHKData(lineupGuarded(function(data:Object):void {
                    if (!data || !(data.cl is Array)) throw new Error("游戏未返回自己的魂卡库存");
                    var owned:Object = {};
                    for each (var inventory:Object in data.cl) owned[lineupId(inventory.ci,1)] = lineupId(inventory.n);
                    for each (var already:int in here.soulCards) if (already) owned[already] = int(owned[already]) + 1;
                    for each (var card:int in goal) if (card && (!owned[card] || --owned[card] < 0))
                        throw new Error("自己的可用魂卡数量不足");
                    stillCurrent();
                    api.saveCard(petId, goal, 0, lineupGuarded(accepted), false);
                }));
            }
        }
    }
}

aola.tools.WxGameUi.install();
