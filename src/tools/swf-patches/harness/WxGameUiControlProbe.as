package {
    import mmo.petfightnew.common.panel.PetSkillTips;
    import mmo.loader.layer.LayerManager;
    import mmo.play.scene.SceneManager;
    import mmo.common.ProgressFullSprite;
    import flash.display.Sprite;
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
    }
}
package mmo.framework.comm {
    public class SocketClient {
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
