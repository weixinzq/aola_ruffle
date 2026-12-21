package {
    import mmo.petfightnew.common.panel.PetSkillTips;
    import mmo.loader.layer.LayerManager;
    import mmo.play.scene.SceneManager;
    import mmo.common.ProgressFullSprite;
    import flash.display.Sprite;
    import mmo.framework.comm.PetClient;
    import mmo.framework.comm.SocketClient;
    import mmo.interfaces.ServiceContainer;
    import mmo.play.activity.helper.Panel_Helper;
    import mmo.controlv2.controlbarskin.ControlBarSkinHandler;
    public class WxGameUiControlProbe extends Sprite {
        public function WxGameUiControlProbe() {
            ControlBarSkinHandler.root=this;
            ControlBarSkinHandler.select(0);
            addChild(LayerManager.getFightingTips());
            addChild(new PetSkillTips());
            addChild(new Sprite());
        }
        public function set fighting(value:Boolean):void {ServiceContainer.fight=value;}
        public function get overlays():String {
            return ProgressFullSprite.actions + "/" +
                LayerManager.getFightingTips().numChildren + "/" +
                LayerManager.getBaseTips().numChildren + "/" + numChildren;
        }
        public function get currentMap():String {return SceneManager.getInstance().key;}
        public function get lastPanel():String {return Panel_Helper.last;}
        public function get workshopSocket():Object {return SocketClient.instance;}
        public function get petClient():Object {return PetClient.instance;}
    }
}
package mmo.framework.comm {
    import flash.events.Event;
    import flash.events.EventDispatcher;
    public class SocketEvent extends Event {
        public var params:Object;
        public function SocketEvent(type:String, data:Object) { super(type); params = data; }
    }
    public class SocketClient extends EventDispatcher {
        public static var instance:SocketClient=new SocketClient();
        public var isConnected:Boolean;
        public var fail:Boolean;
        public var calls:int;
        public var extension:int;
        public var command:String;
        public var parameters:Object;
        public function sendXtMsg(id:int, cmd:String, param:*):void {
            if (fail) throw new Error("fixture failure");
            calls++;
            extension=id; command=cmd; parameters=param;
        }
    }
    public class PetClient {
        public static const RSPN_VIEW_ALL_PM:String="2212";
        public static const RSPN_SET_PM_BATTLE_LIST:String="2213";
        public static var instance:PetClient=new PetClient();
        public var ids:Array=[111,222], reads:int=0, singleReads:int=0, writes:int=0;
        private static function padded(list:Array):String {
            var out:Array=list.concat();
            while(out.length<6) out.push(0);
            return out.join("#");
        }
        public function viewAllPM():void {
            ++reads;
            var rows:Array=[];
            for each(var id:int in ids) rows.push({pmSView:{i:id,r:1,m:700,nm:"pet",pcp:'<p soc="0:0#0:0#0:0#0:0#0:0" tt="|" ctk="0_0"/>'}});
            SocketClient.instance.dispatchEvent(new SocketEvent("2212",{
                pms:padded(ids), pmList:rows, cui:4, prv:[{i:4,n:"反击",useUp:1}]
            }));
        }
        public function viewSinglePM(id:int):void { ++singleReads; }
        public function setPmBattleList(idsText:String):void {
            ++writes; ids=idsText.split("#");
            SocketClient.instance.dispatchEvent(new SocketEvent("2213",{pms:padded(ids)}));
        }
    }
}
package mmo.interfaces.pet.fight { public interface IPetFight {} }
package mmo.interfaces.control { public interface IControlService {} }
package mmo.interfaces {
    import mmo.interfaces.pet.fight.IPetFight;
    public class ServiceContainer {
        public static var fight:Boolean=false;
        public static var button:Object;
        public static function getService(cls:Object):Object {
            if (cls===IPetFight) return {isFighting:function():Boolean {return fight;}};
            return {commonMapButton:button};
        }
    }
}
package mmo.play.activity.helper {
    public class Panel_Helper {
        public static var last:String;
        public static function loadResAndShow(resource:String,cls:String,params:Object=null):void {
            last=resource+" "+cls+(params ? " "+params.tab : "");
        }
    }
}
package mmo.controlv2.controlbarskin {
    import aola.theme.t10.mmo.controlv2.controlbarskin.skin.Skin10;
    import flash.display.Sprite;
    import mmo.interfaces.ServiceContainer;
    public class ControlBarSkinHandler {
        public static var root:Sprite;
        public static function select(id:int):void {
            if(root.numChildren) root.removeChildAt(0);
            var view:Sprite=id==10 ? new Skin10() : new Sprite();
            root.addChild(view);
            ServiceContainer.button=view.addChild(new Sprite());
        }
        public static function applyTheme(id:int,request:int):String {
            if(!ServiceContainer.fight) select(id);
            return JSON.stringify({status:ServiceContainer.fight ? "WaitingBattleEnd" : "Applied",themeId:id,requestId:request});
        }
    }
}
package aola.theme.t10.mmo.controlv2.controlbarskin.skin {
    import flash.display.Sprite;
    public class Skin10 extends Sprite {}
}

package mmo.common {
    public class ProgressFullSprite {
        public static var actions:String="";
        public static function close():void {actions+="C";}
        public static function unlockScreen():void {actions+="U";}
    }
}
package mmo.loader.layer {
    import flash.display.Sprite;
    public class LayerManager {
        private static function make():Sprite {var s:Sprite=new Sprite(); s.addChild(new Sprite()); return s;}
        private static var base:Sprite=make();
        private static var battle:Sprite=make();
        public static function getFightingTips():Sprite {return battle;}
        public static function getBaseTips():Sprite {return base;}
    }
}
package mmo.petfightnew.common.panel {
    import flash.display.Sprite;
    public class PetSkillTips extends Sprite {}
}

package mmo.play.scene {
    public class SceneManager {
        private static var instance:SceneManager=new SceneManager();
        public static function getInstance():SceneManager {return instance;}
        public var key:String;
        public function loadScene(id:String):void {key=id;}
    }
}
